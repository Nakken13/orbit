//! What Mission Control draws: filters, what changed, rows, the peek, and details of one row.

use eframe::egui::{
    self, Align, Align2, Color32, Context, Id, Layout, Popup, Rangef, Rect, Sense, Shape, StrokeKind, Ui,
    UiBuilder, pos2, vec2,
};

use super::list::{Entry, FILTERS, Filter};
use super::{ACKNOWLEDGE, Act, HOUR, INSPECT, Mission, PEEK, SNOOZE, SNOOZE_LONG, TEN_MINUTES, UPDATE};
use crate::app::App;
use crate::app::controls::{
    Blank, Button, Entry as MenuEntry, Field, autofocus, dropdown, icon_button, menu, row, scroll, segmented,
};
use crate::app::status::{Status, age_ms, count, elapsed, next_age};
use crate::app::widgets::{line, measure, panel, sign, text};
use crate::claude::feed::{Event, EventKind};
use crate::icons::Icon;
use crate::settings::Action;
use crate::terminal::render::{CursorLook, Geometry, Spec, build, cell_size, excerpt};
use crate::theme::{self, border, icon, radius, size, space};

const WIDEST: f32 = 1160.0;
const ROW: f32 = 30.0;
const GAP: f32 = 1.0;
/// Rows of an almost empty list, so that a filter does not make the panel jump.
const FEWEST: f32 = 6.0;
/// The two lines of details, and the line of keys.
const DETAILS: f32 = 42.0;
const KEYS: f32 = 18.0;
/// Under this width the filters are in one dropdown.
const SEGMENTS: f32 = 760.0;
/// Refresh of a terminal that is only looked at, in milliseconds.
const PEEK_CADENCE: u32 = 250;

/// Widths of the columns. Those without room are 0, and the details still say what they said.
struct Columns {
    state: f32,
    name: f32,
    project: f32,
    doing: f32,
    last: f32,
}

/// Mark of an alert that was silenced, and the age.
const AGE: f32 = 72.0;

impl Columns {
    fn of(width: f32) -> Self {
        let state = if width < 420.0 { icon::TEXT + space::M } else { 184.0 };
        let rest = width - state - AGE - 2.0 * space::S;
        let parts = match width {
            900.0.. => [0.25, 0.19, 0.25, 0.31],
            620.0.. => [0.38, 0.26, 0.36, 0.0],
            _ => [1.0, 0.0, 0.0, 0.0],
        };
        let [name, project, doing, last] = parts.map(|part| part * rest);
        Self { state, name, project, doing, last }
    }
}

/// An event in few words: the state is beside it.
fn happened(e: &Event) -> String {
    let (words, tool) = match &e.kind {
        EventKind::SessionStarted => ("Conversation started", None),
        EventKind::PromptSubmitted => ("Prompt submitted", None),
        EventKind::ToolStarted(tool) => ("Tool started", Some(tool)),
        EventKind::PermissionRequested(tool) => ("Permission requested", tool.as_ref()),
        EventKind::PermissionResolved(tool) => ("Permission answered", tool.as_ref()),
        EventKind::QuestionAsked => ("Question asked", None),
        EventKind::QuestionResolved => ("Question answered", None),
        EventKind::ResponseFinished => ("Response ready", None),
        EventKind::Interrupted => ("Interrupted", None),
        EventKind::Failed(why) => (*why, None),
        EventKind::LimitReached => ("Rate limited", None),
        EventKind::SignalLost => ("Hooks turned off", None),
        EventKind::Exited => ("Exited", None),
    };
    tool.map_or_else(|| words.to_owned(), |t| format!("{words}: {t}"))
}

/// The state with its reason, and who says so.
fn explained(s: &Status) -> String {
    let source = match s.since_ms {
        _ if s.inferred => ". Orbit concluded it from other events",
        Some(_) if s.needs_attention() => ". Reported by Claude Code",
        _ => "",
    };
    format!("{}{source}", s.describe())
}

impl App {
    pub(super) fn mission_panel(&mut self, ctx: &Context, m: &mut Mission, all: &[Entry]) -> Option<Act> {
        let mut act = None;
        let window = ctx.content_rect();
        let id = Id::unique("mission");
        let area = egui::Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0.0, space::XL));
        let shown = egui::Modal::new(id)
            .area(area)
            .backdrop_color(Color32::from_black_alpha(120))
            .frame(panel(ctx).inner_margin(space::S).corner_radius(radius::DIALOG))
            .show(ctx, |ui| {
                ui.set_width((window.width() - 2.0 * space::XL - 2.0 * space::S).min(WIDEST));
                ui.spacing_mut().item_spacing.y = space::XS;
                let before = m.list.filter;
                let (asked, typed) = self.mission_top(ui, m);
                act = asked;
                filters(ui, &mut m.list.filter);
                if typed || before != m.list.filter {
                    m.list.restart(all);
                }
                if news(ui, m, all) {
                    act = Some(Act::Update);
                }
                let below = DETAILS + KEYS + 3.0 * space::XS + space::S + space::L;
                let room = window.bottom() - ui.cursor().top() - below;
                let fitting = ((room + GAP) / (ROW + GAP)).floor().max(1.0);
                let rows = (all.len() as f32).max(FEWEST).min(fitting);
                let size = vec2(ui.available_width(), rows * (ROW + GAP) - GAP);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let mut left = rect;
                if m.peek {
                    left.max.x = rect.left() + (rect.width() * 0.4).max(220.0);
                }
                let mut ui_rows = ui.new_child(UiBuilder::new().max_rect(left).id_salt("rows"));
                let (asked, hovered) = self.mission_rows(&mut ui_rows, m, all);
                act = asked.or(act.take());
                let entry = |id: &Option<String>| all.iter().find(|e| Some(&e.id) == id.as_ref());
                if m.peek {
                    let place = Rect::from_min_max(pos2(left.right() + space::M, rect.top()), rect.max);
                    self.mission_peek(ui, m, entry(&m.list.cursor), place);
                }
                // A list that goes on has a line of its own at its end.
                let whole = m.list.rows.len() as f32 <= rows;
                m.pointed |=
                    ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_))));
                let pointed = entry(&hovered).filter(|_| m.pointed);
                self.mission_details(ui, pointed.or(entry(&m.list.cursor)), whole);
                keys(ui);
            });
        if shown.should_close() { Some(Act::Close) } else { act }
    }

    /// Title, the field and two buttons. Returns whether the user closed the list, and whether they typed.
    fn mission_top(&self, ui: &mut Ui, m: &mut Mission) -> (Option<Act>, bool) {
        let (mut asked, mut typed) = (None, false);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(120.0, icon::HIT), Sense::hover());
            let at = pos2(r.left() + space::S, r.center().y);
            text(ui.painter(), at, "Mission Control", theme::semibold(size::STRONG), theme::TEXT, r.width());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let shortcut = self.settings.shortcut(Action::MissionControl);
                let tip = shortcut.map_or("Close".to_owned(), |s| format!("Close ({s})"));
                if icon_button(ui, Icon::Close, &tip).clicked() {
                    asked = Some(Act::Close);
                }
                let words = "Handles the requests one after another";
                let shortcut = self.settings.shortcut(Action::Intervene);
                let tip = shortcut.map_or(words.to_owned(), |s| format!("{words} ({s})"));
                if Button::quiet("Intervene").tip(&tip).show(ui).clicked() {
                    asked = Some(Act::Intervene);
                }
                let tip = format!("Shows the screen of the selected session ({PEEK})");
                if Button::quiet("Peek").tip(&tip).on(m.peek).show(ui).clicked() {
                    m.peek = !m.peek;
                }
                typed =
                    autofocus(ui, Field::new(&mut m.list.query).hint("Filter by name or project")).changed();
            });
        });
        (asked, typed)
    }

    /// Returns what the user asked for, and the row under the pointer.
    fn mission_rows(&self, ui: &mut Ui, m: &mut Mission, all: &[Entry]) -> (Option<Act>, Option<String>) {
        let (mut act, mut hovered) = (None, None);
        let height = ui.available_height();
        let moved = std::mem::take(&mut m.list.moved);
        if m.list.rows.is_empty() {
            let words = if all.is_empty() { "There is no session yet" } else { "No session matches" };
            Blank::empty(words).show(ui);
            return (None, None);
        }
        let now = self.now_ms();
        scroll(ui, "mission", Rangef::new(height, height), |ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            for id in m.list.rows.clone() {
                let Some(e) = all.iter().find(|e| e.id == id) else { continue };
                let on = m.list.cursor.as_ref() == Some(&id);
                let r = row(ui, ROW, on, || format!("{}: {}", e.name, e.status.describe()), None);
                if on && moved {
                    r.scroll_to_me(None);
                }
                if r.gained_focus() {
                    m.list.cursor = Some(id.clone());
                }
                if r.clicked() {
                    act = Some(Act::Go(Some(id.clone())));
                }
                if !ui.is_rect_visible(r.rect) {
                    continue;
                }
                let inside = ui.rect_contains_pointer(r.rect);
                if inside {
                    hovered = Some(id.clone());
                }
                // Its menu is outside the row, and must not go when the pointer enters it.
                let menu_open = m.menu_of.as_ref() == Some(&id) && Popup::is_any_open(ui.ctx());
                let mut right = r.rect.right() - space::S;
                if inside || menu_open {
                    let (asked, left) = row_buttons(ui, r.rect, e, m);
                    act = asked.or(act.take());
                    right = left;
                }
                paint_row(ui, r.rect, right, inside || menu_open, e, now);
            }
        });
        (act, hovered)
    }

    /// The last useful lines of a terminal, at a size that can be read. It takes no input, and the program does
    /// not learn of it.
    fn mission_peek(&mut self, ui: &Ui, m: &mut Mission, e: Option<&Entry>, rect: Rect) {
        let edge = line(ui.ctx(), border::NORMAL, theme::BORDER);
        ui.painter().rect(rect, radius::PANEL, theme::TERMINAL, edge, StrokeKind::Inside);
        let Some(e) = e else { return };
        let inner = rect.shrink(space::S);
        let live = self.live.get(&e.id);
        let Some((run, term)) = live.and_then(|l| Some((l.run, l.term.as_ref()?))) else {
            let words = e.status.describe();
            let font = theme::ui_font(size::BODY);
            let left = rect.center().x - measure(ui.painter(), &words, font.clone()).min(inner.width()) / 2.0;
            text(ui.painter(), pos2(left, rect.center().y), &words, font, theme::SECONDARY, inner.width());
            return;
        };
        // The canvas has just put it to rest if it is out of view there.
        term.set_cadence(PEEK_CADENCE);
        let ppp = ui.ctx().pixels_per_point();
        let snap = |v: f32| (v * ppp).round() / ppp;
        let grid = term.size();
        let cell = cell_size(size::SMALL.points(), self.ratio);
        let rows = ((inner.height() / cell.y) as usize).clamp(1, grid.rows.into());
        let cols = ((inner.width() / cell.x).ceil() as usize).clamp(1, grid.cols.into());
        let spec = Spec::new(cell, self.ratio, ppp, rows, cols, CursorLook::None);
        let origin = pos2(snap(inner.left()), snap(inner.top()));
        let key = (run, term.generation(), self.glyphs.epoch(), spec);
        let kept = m.peeked.take().filter(|p| p.0 == key);
        let (_, geometry) = m.peeked.insert(kept.unwrap_or_else(|| {
            let mesh = term.with(|t| {
                let lines = excerpt(t.grid(), rows, cols, usize::MAX);
                build(t, lines, &spec, &mut self.glyphs, &self.ctx)
            });
            (key, Geometry::new(mesh))
        }));
        let mesh = geometry.at(origin, 1.0);
        ui.painter().with_clip_rect(inner.intersect(ui.clip_rect())).add(Shape::Mesh(mesh));
    }

    /// Two lines about one session: why it is in its state, then where it is and what happened last.
    fn mission_details(&self, ui: &mut Ui, e: Option<&Entry>, line_above: bool) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), DETAILS), Sense::hover());
        let p = ui.painter();
        if line_above {
            p.hline(rect.x_range(), rect.top(), line(ui.ctx(), border::NORMAL, theme::BORDER));
        }
        let Some(e) = e else { return };
        let now = self.now_ms();
        let session = self.doc.locate(&e.id).map(|(_, s)| s);
        let branch = session.and_then(|s| s.cwd.as_ref()).and_then(|d| self.git.get(d)).map(|g| g.branch);
        let last = e.last.as_ref().map(|l| {
            let guess =
                if l.confidence == crate::claude::state::Confidence::Inferred { " (inferred)" } else { "" };
            let age = age_ms(l.at_ms, now);
            ui.ctx().request_repaint_after(next_age(age, now));
            format!("{}{guess}  {}", happened(l), elapsed(age))
        });
        let place = [Some(e.workspace.clone()), e.project.clone(), branch, last];
        let place = place.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let left = rect.left() + space::S;
        let width = rect.width() - 2.0 * space::S;
        let font = theme::ui_font(size::SMALL);
        let name = text(
            p,
            pos2(left, rect.top() + 14.0),
            &e.name,
            theme::semibold(size::SMALL),
            theme::TEXT,
            width * 0.4,
        );
        let after = name + space::S;
        let why = explained(&e.status);
        text(p, pos2(left + after, rect.top() + 14.0), &why, font.clone(), theme::TEXT, width - after);
        text(p, pos2(left, rect.top() + 31.0), &place, font, theme::SECONDARY, width);
    }
}

fn filters(ui: &mut Ui, filter: &mut Filter) {
    if ui.available_width() >= SEGMENTS {
        segmented(ui, filter, &FILTERS, None);
        return;
    }
    let shown = FILTERS.iter().find(|f| f.0 == *filter).map_or("", |f| f.1);
    dropdown(ui, shown, 180.0, None, |ui| {
        for (value, label) in FILTERS {
            if MenuEntry::new(label).chosen(value == *filter).show(ui).clicked() {
                *filter = value;
            }
        }
    });
}

/// What changed since the list was put in order. The line is always there, so that the rows never move.
/// Returns whether the user wants to see it.
fn news(ui: &mut Ui, m: &Mission, all: &[Entry]) -> bool {
    let news = m.list.news(all);
    let width = ui.available_width();
    let line = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(vec2(width, icon::HIT), line, |ui| {
        ui.set_min_size(vec2(width, icon::HIT));
        let Some(first) = news.first() else {
            let (rect, _) = ui.allocate_exact_size(vec2(width, icon::HIT), Sense::hover());
            let words = match m.list.rows.len() {
                0 => String::new(),
                1 => count(1, "session"),
                n => format!("{}, most urgent first", count(n, "session")),
            };
            let at = pos2(rect.left() + space::S, rect.center().y);
            text(ui.painter(), at, &words, theme::ui_font(size::SMALL), theme::SECONDARY, width);
            return false;
        };
        let words = match news.len() {
            1 => format!("New: {}, {}", first.name, first.status.words()),
            n => format!("{n} new: {}, {} and others", first.name, first.status.words()),
        };
        let button = format!("Update list ({UPDATE})");
        let button = Button::quiet(&button);
        let room = width - button.measure(ui.painter()).x - 2.0 * space::S;
        let font = theme::semibold(size::SMALL);
        let wide =
            (icon::TEXT + 2.0 * space::S + measure(ui.painter(), &words, font.clone()) + 1.0).min(room);
        let (rect, _) = ui.allocate_exact_size(vec2(wide, icon::HIT), Sense::hover());
        let at = pos2(rect.left() + space::S, rect.center().y);
        sign(ui.painter(), at, first.status.kind.icon(), first.status.color());
        let left = icon::TEXT + space::S;
        text(ui.painter(), at + vec2(left, 0.0), &words, font, theme::TEXT, wide - left - space::S);
        button.show(ui).clicked()
    })
    .inner
}

/// Buttons at the right end of the row under the pointer. Returns where they begin.
fn row_buttons(ui: &mut Ui, rect: Rect, e: &Entry, m: &mut Mission) -> (Option<Act>, f32) {
    let mut act = None;
    let place = UiBuilder::new()
        .max_rect(rect.shrink2(vec2(space::XS, 0.0)))
        .layout(Layout::right_to_left(Align::Center))
        .id_salt(("buttons", &e.id));
    let mut ui = ui.new_child(place);
    ui.spacing_mut().item_spacing.x = 0.0;
    if icon_button(&mut ui, Icon::Panel, &format!("Go there and open the inspector ({INSPECT})")).clicked() {
        act = Some(Act::Inspect(e.id.clone()));
    }
    if e.status.needs_attention() {
        let r = icon_button(&mut ui, Icon::Clock, "Snooze");
        if r.clicked() {
            m.menu_of = Some(e.id.clone());
        }
        menu(&r, |ui| {
            let mut entry = |label, keys: super::Shortcut, chosen: Act| {
                if MenuEntry::new(label).shortcut(Some(keys.to_string())).show(ui).clicked() {
                    act = Some(chosen);
                }
            };
            entry("10 minutes", SNOOZE, Act::Snooze(e.id.clone(), TEN_MINUTES));
            entry("1 hour", SNOOZE_LONG, Act::Snooze(e.id.clone(), HOUR));
            // An acknowledged alert comes back with the next request, so it is the same thing.
            entry("Until it changes", ACKNOWLEDGE, Act::Acknowledge(e.id.clone()));
        });
        let tip = format!("Acknowledge ({ACKNOWLEDGE}). The session keeps waiting");
        if icon_button(&mut ui, Icon::Check, &tip).clicked() {
            act = Some(Act::Acknowledge(e.id.clone()));
        }
    }
    (act, ui.min_rect().left() - space::S)
}

fn paint_row(ui: &Ui, rect: Rect, right: f32, buttons: bool, e: &Entry, now: u64) {
    let p = ui.painter();
    let columns = Columns::of(rect.width());
    let (s, y) = (&e.status, rect.center().y);
    let small = theme::ui_font(size::SMALL);
    let quiet = s.needs_attention() && !s.alerting();
    let ink = if quiet { theme::SECONDARY } else { s.color() };
    let mut x = rect.left() + space::S;
    let cell = |x: f32, words: &str, font: egui::FontId, color: Color32, width: f32| {
        text(p, pos2(x, y), words, font, color, (width - space::S).min(right - x))
    };

    let signed = if quiet { theme::alpha(s.color(), 0.6) } else { s.color() };
    sign(p, pos2(x, y), s.kind.icon(), signed);
    if columns.state > 100.0 {
        let left = icon::TEXT + space::S;
        // The cause of an error has a column of its own.
        let words = if s.code.is_some() { s.words() } else { s.kind.label().to_owned() };
        let used = cell(x + left, &words, small.clone(), ink, columns.state - left);
        if s.inferred {
            let at = left + used + space::XS;
            cell(x + at, "(inferred)", small.clone(), theme::SECONDARY, columns.state - at);
        }
    }
    x += columns.state;
    let name = if s.faint() || quiet { theme::SECONDARY } else { theme::TEXT };
    cell(x, &e.name, theme::semibold(size::BODY), name, columns.name);
    x += columns.name;
    let last = e.last.as_ref().map(happened).unwrap_or_default();
    let others = [
        (e.project.as_deref().unwrap_or_default(), columns.project),
        (s.description().unwrap_or_default(), columns.doing),
        (last.as_str(), columns.last),
    ];
    for (words, width) in others {
        cell(x, words, small.clone(), theme::SECONDARY, width);
        x += width;
    }

    if buttons {
        return;
    }
    if let Some(age) = s.age_ms(now) {
        ui.ctx().request_repaint_after(next_age(age, now));
        let age = elapsed(age);
        let width = measure(p, &age, small.clone());
        text(p, pos2(right - width, y), &age, small, theme::SECONDARY, width + 1.0);
    }
    if quiet {
        let mark = if s.acknowledged { Icon::Check } else { Icon::Clock };
        sign(p, pos2(rect.right() - AGE, y), mark, theme::SECONDARY);
    }
}

fn keys(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), KEYS), Sense::hover());
    let font = theme::ui_font(size::CAPTION);
    let mut x = rect.left() + space::S;
    let all = [
        ("Enter".to_owned(), "Go"),
        (PEEK.to_string(), "Peek at its screen"),
        (ACKNOWLEDGE.to_string(), "Acknowledge"),
        (SNOOZE.to_string(), "Snooze 10 min"),
        (SNOOZE_LONG.to_string(), "Snooze 1 h"),
        (INSPECT.to_string(), "Inspector"),
        (UPDATE.to_string(), "Update list"),
        ("Esc".to_owned(), "Close"),
    ];
    for (key, what) in all {
        let p = ui.painter();
        let width = |t: &str| measure(p, t, font.clone());
        if x + width(&key) + space::XS + width(what) > rect.right() {
            break;
        }
        x += text(p, pos2(x, rect.center().y), &key, font.clone(), theme::TEXT, f32::INFINITY) + space::XS;
        x +=
            text(p, pos2(x, rect.center().y), what, font.clone(), theme::SECONDARY, f32::INFINITY) + space::L;
    }
}
