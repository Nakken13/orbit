//! Header of a terminal frame and its buttons.

use std::sync::Arc;

use eframe::egui::{self, FontId, Galley, Painter, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};

use crate::app::canvas::Menu;
use crate::app::canvas::input::Hit;
use crate::app::controls::{behind, menu};
use crate::app::status::{Status, elapsed};
use crate::app::widgets::{elided, line, put, whole};
use crate::app::{App, HEADER, PAD};
use crate::geometry::Detail;
use crate::icons::{self, Icon};
use crate::model::Session;
use crate::settings::Action;
use crate::theme::size::{self, Size};
use crate::theme::{self, border, icon, radius, space};

/// Heights at which a header has all its sizes, from `DESIGN_SYSTEM.md` § Density.
const REGULAR: f32 = 34.0;
const COMPACT: f32 = 28.0;
/// From this height a header is Regular. Its line takes one point of the strip it has at 85% zoom.
const FULL: f32 = REGULAR - 1.01;
/// What a long name keeps while other fields leave.
const NAME: f32 = 120.0;
/// A cut project or branch narrower than this says nothing.
const LEAST: f32 = 56.0;
const TAG: &str = "Typing";
const TAG_HEIGHT: f32 = 18.0;
/// How far letters go below the middle of their line, as a part of their size.
const BELOW: f32 = 0.65;

/// What the canvas knows about a card beside its session.
pub(super) struct Card<'a> {
    pub status: &'a Status,
    pub now: u64,
    pub hovered: bool,
    /// It has the keyboard.
    pub owner: bool,
    /// Another agent works in the same tree.
    pub conflict: bool,
}

/// Sizes that go with the height of a header.
struct Look {
    side: f32,
    name: Size,
    other: Size,
    icon: f32,
    button: f32,
}

impl Look {
    fn of(height: f32) -> Self {
        if height <= FULL {
            let button = 20.0_f32.min(height);
            return Self { side: space::S, name: size::SMALL, other: size::CAPTION, icon: 12.0, button };
        }
        let grown = (height / REGULAR).clamp(1.0, 1.6);
        Self {
            side: 10.0 * grown,
            name: size::zoomed(size::BODY, grown),
            other: size::zoomed(size::SMALL, grown),
            icon: icon::TEXT * grown,
            button: 22.0 * grown,
        }
    }
}

/// Hands out the width that the sign and the name leave. The first field without room ends it, so that a
/// narrower header never shows a field that a wider one lacks.
struct Room {
    left: f32,
    over: bool,
}

impl Room {
    fn fits(&mut self, width: f32) -> bool {
        self.over |= width > self.left;
        if !self.over {
            self.left -= width;
        }
        !self.over
    }
}

impl App {
    /// The rows start 40 points times the zoom under the top of the card. The header takes that strip and
    /// never more, whatever its text needs.
    pub(in crate::app::canvas) fn header_height(&self, level: Detail) -> f32 {
        let zoom = self.zoom();
        let strip = (HEADER + PAD) as f32 * zoom - 1.0;
        match level {
            Detail::Interactive if strip > FULL => (HEADER as f32 * zoom).max(REGULAR).min(strip),
            Detail::Interactive => strip.min(COMPACT),
            Detail::Preview => COMPACT,
            Detail::Overview => f32::MAX,
        }
    }

    pub(super) fn paint_header(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        s: &Session,
        r: Rect,
        h: f32,
        card: &Card<'_>,
    ) {
        let Card { status, owner, .. } = *card;
        let look = Look::of(h);
        let header = Rect::from_min_size(r.min, vec2(r.width(), h));
        let corners =
            egui::CornerRadius { sw: 0, se: 0, ..radius::zoomed(radius::PANEL, self.zoom()).into() };
        p.rect_filled(header, corners, if owner { theme::RAISED } else { theme::HEADER });
        p.hline(header.x_range(), header.bottom(), line(p.ctx(), border::NORMAL, theme::BORDER));
        let p = &p.with_clip_rect(header.intersect(p.clip_rect()));
        let y = header.center().y;
        // In a low header the text moves up: letters go further below the middle of their line than above.
        let text = y - (y + look.name.points() * BELOW - header.bottom()).max(0.0);
        let sign = |x: f32| Rect::from_center_size(pos2(x + look.icon / 2.0, y), Vec2::splat(look.icon));

        let mut x = header.left() + look.side + if owner { border::OWNER } else { 0.0 };
        let mut right = header.right() - look.side;
        if card.hovered {
            let free = right - x - 2.0 * (look.icon + space::S);
            right = self.header_buttons(ui, p, s, pos2(right, y), look.button, free);
        }
        let end = right;

        let kind = if s.kind.is_claude() { Icon::Claude } else { Icon::Shell };
        icons::draw(p, kind, sign(x), theme::SECONDARY);
        x += look.icon + space::S;

        let other = theme::ui_font(look.other);
        let name = whole(p, &s.name, theme::semibold(look.name), theme::TEXT);
        let mark = look.icon + space::S;
        let mut room = Room { left: right - x - name.size().x.min(NAME) - mark, over: false };
        let bell = self.bell(ui, &s.id, owner) && room.fits(mark);
        let conflict = card.conflict && room.fits(mark);
        let color = status.color();
        let label = whole(p, status.kind.label(), other.clone(), color);
        let word = room.fits(label.size().x + space::XS);
        let tag = owner && h >= TAG_HEIGHT;
        let tag = tag.then(|| whole(p, TAG, theme::semibold(size::CAPTION), theme::CANVAS));
        let tag_width = |g: &Arc<Galley>| g.size().x + space::M;
        let tag = tag.filter(|g| room.fits(tag_width(g) + space::S));
        let time = status.age_ms(card.now).filter(|_| !card.hovered);
        let time = time.map(|ms| whole(p, &elapsed(ms), other.clone(), theme::SECONDARY));
        let time = time.filter(|g| room.fits(g.size().x + space::S));
        // An error says its cause, and an end its code.
        let words = status.words();
        let full = (words != status.kind.label()).then(|| whole(p, &words, other.clone(), color));
        let label = full.filter(|g| room.fits(g.size().x - label.size().x)).unwrap_or(label);

        if let Some(g) = time {
            right -= g.size().x;
            put(p, pos2(right, text), g);
            right -= space::S;
        }
        if word {
            right -= label.size().x;
            put(p, pos2(right, text), label);
            right -= space::XS;
        }
        right -= look.icon;
        icons::draw(p, status.kind.icon(), sign(right), color);
        let tip = |on: Rect, what: &str, words: &str| {
            let on = on.intersect(p.clip_rect());
            ui.interact(on, ui.scope_id().with((what, &s.id)), Sense::hover()).on_hover_text(words);
        };
        let state = Rect::from_x_y_ranges(right..=end, header.top() + 2.0..=header.bottom() - 2.0);
        tip(state, "status", &status.describe());
        for (shown, icon, color, words) in [
            (
                conflict,
                Icon::Layers,
                theme::WAITING,
                "Another agent is working in the same Git working tree. Their edits can collide.",
            ),
            (bell, Icon::Bell, theme::TEXT, "The program rang the bell"),
        ] {
            if shown {
                right -= mark;
                icons::draw(p, icon, sign(right), color);
                tip(sign(right), words, words);
            }
        }
        right -= space::S;

        let tagged = tag.as_ref().map_or(0.0, |g| tag_width(g) + space::S);
        let name = fitted(p, name, right - x - tagged, 2.0 * look.name.points());
        let wide = name.as_ref().map_or(0.0, |g| g.size().x);
        let place = Rect::from_x_y_ranges(x..=x + wide, header.y_range());
        if self.rename_here(ui, s, place, right) {
            return;
        }
        let Some(name) = name else { return };
        let cut = name.elided;
        put(p, pos2(x, text), name);
        x = place.right() + space::S;
        if let Some(g) = tag {
            let around = Rect::from_min_size(pos2(x, y - TAG_HEIGHT / 2.0), vec2(tag_width(&g), TAG_HEIGHT));
            p.rect_filled(around, radius::CONTROL, theme::OWNER);
            put(p, pos2(x + space::M / 2.0, text), g);
            x = around.right() + space::S;
        }
        if !cut && !room.over {
            self.paint_place(p, s, pos2(x, text), &other, right - x);
        }
    }

    /// Project, then branch. The branch is cut before the project.
    fn paint_place(&self, p: &Painter, s: &Session, at: Pos2, font: &FontId, room: f32) {
        let project = s.project().filter(|p| *p != s.name);
        let branch = s.cwd.as_ref().and_then(|d| self.git.get(d)).map(|g| {
            let changed = if g.dirty == Some(true) { " *" } else { "" };
            format!("{}{changed}", g.branch)
        });
        let draw = |text: &str| whole(p, text, font.clone(), theme::SECONDARY);
        let galley = match (project, branch) {
            (Some(project), Some(branch)) => {
                let both = draw(&format!("{project} · {branch}"));
                if room >= both.size().x {
                    both
                } else {
                    let first = draw(&project);
                    if room >= first.size().x + LEAST { both } else { first }
                }
            }
            (Some(one), None) | (None, Some(one)) => draw(&one),
            (None, None) => return,
        };
        if let Some(galley) = fitted(p, galley, room, LEAST) {
            put(p, at, galley);
        }
    }

    /// Buttons of the terminal under the pointer. Returns where the next field ends. `free` is what the two
    /// signs leave. The inspector goes first, then all of them: the menu of the card has them too.
    fn header_buttons(
        &mut self,
        ui: &mut Ui,
        p: &Painter,
        s: &Session,
        end: Pos2,
        size: f32,
        free: f32,
    ) -> f32 {
        // The sign of the last button ends where the fields do.
        let inner = size * space::XS / 22.0;
        let mut right = end.x + inner;
        let step = size + 2.0;
        let inspector = self.tip(Action::Inspector);
        let all = [(Icon::Close, "Close terminal"), (Icon::More, "More actions"), (Icon::Panel, &inspector)];
        let shown = match free / step {
            n if n >= 3.0 + NAME / step => 3,
            n if n >= 2.0 => 2,
            _ => return end.x,
        };
        for (icon, tip) in all.into_iter().take(shown) {
            let b = Rect::from_center_size(pos2(right - size / 2.0, end.y), Vec2::splat(size));
            let resp = self.frame_button(ui, b, &s.id, tip);
            let tint = behind(ui, p, &resp);
            icons::draw(p, icon, b.shrink(inner), tint);
            if resp.clicked() {
                match icon {
                    Icon::Close => self.request_close(vec![s.id.clone()]),
                    Icon::More => {
                        self.canvas.menu = Menu::Session(s.id.clone());
                        self.select_only(&s.id);
                    }
                    _ => self.inspect(&s.id),
                }
            }
            if icon == Icon::More {
                menu(&resp, |ui| self.context_menu(ui));
            }
            resp.on_hover_text(tip);
            right -= step;
        }
        right - space::XS
    }

    /// Whether the program rang while something else had the keyboard. Says nothing about a Claude session.
    fn bell(&self, ui: &Ui, id: &str, owner: bool) -> bool {
        let Some(t) = self.terminal(id) else { return false };
        if owner && ui.input(|i| i.focused) {
            t.hear_bell();
        }
        t.rang()
    }

    /// Clickable area inside a frame, inactive while another frame covers it.
    pub(super) fn frame_button(&mut self, ui: &Ui, rect: Rect, session: &str, name: &str) -> egui::Response {
        let covered = !matches!(self.hit(rect.center()), Hit::Header(id) | Hit::Body(id) | Hit::Edge(id, _) if id == session);
        let sense = if covered { Sense::hover() } else { Sense::click() };
        if !covered {
            self.canvas.buttons.push(rect);
        }
        let r = ui.interact(rect, ui.scope_id().with((session, name)), sense);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !covered, name));
        r
    }
}

/// The same text within `width`, or nothing when it would be cut to less than `least`. One that fits is not
/// laid out again.
fn fitted(p: &Painter, text: Arc<Galley>, width: f32, least: f32) -> Option<Arc<Galley>> {
    if text.size().x <= width {
        return Some(text);
    }
    let format = &text.job.sections[0].format;
    (width >= least).then(|| elided(p, text.text(), format.font_id.clone(), format.color, width))
}
