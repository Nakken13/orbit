//! Left side of the dialog: the list of entries, and their places on the canvas.

use eframe::egui::{
    Align, Align2, EventFilter, Key, Layout, Modifiers, Popup, Rangef, Role, Sense, StrokeKind, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};

use super::dialog::{Room, remove};
use super::draft::{Draft, Now};
use super::entry::{Entry, Type};
use super::place::next_to;
use crate::app::App;
use crate::app::controls::{
    Button, Entry as Choice, by_key, dropdown, icon_button, menu, row, scroll, segmented,
};
use crate::app::widgets::{line, sign, text};
use crate::geometry::{Rect, bounds, point};
use crate::icons::Icon;
use crate::theme::{self, border, icon, radius, size, space};

const ROW: f32 = 44.0;
const PREVIEW: f32 = 148.0;

#[derive(Default)]
pub(super) struct Board {
    /// In a low window, whether the places are shown and not the list.
    places: bool,
    /// A row of the list had the keyboard in the last frame.
    pub(super) on_row: bool,
    /// The row of the current entry takes the keyboard in the next frame.
    pub(super) row_next: bool,
    held: Option<Held>,
    /// The entries are to become a template.
    pub(super) save: bool,
}

/// An entry under the pointer. The preview keeps its scale meanwhile.
#[derive(Clone, Copy)]
struct Held {
    key: u64,
    area: Rect,
    /// From the middle of the entry to the pointer.
    grip: (f64, f64),
}

impl App {
    pub(super) fn composer_board(
        &mut self,
        ui: &mut Ui,
        d: &mut Draft,
        now: &mut Now,
        room: Room,
        add: bool,
    ) {
        self.keep_up(d, now);
        let mut left = room.body;
        if room.low {
            if add {
                d.board.places = false;
            }
            segmented(ui, &mut d.board.places, &[(false, "Entries"), (true, "Positions")], None);
            left -= icon::HIT + space::S;
        }
        let was = std::mem::take(&mut d.board.on_row);
        if !room.low || !d.board.places {
            let places = if room.low { 0.0 } else { PREVIEW + icon::HIT + 2.0 * space::S };
            self.composer_list(ui, d, now, left - places, add);
        } else if was {
            d.board.row_next = false;
        }
        if !room.low || d.board.places {
            let height = if room.low { left - icon::HIT - space::S } else { PREVIEW };
            self.composer_places(ui, d, now, height);
        }
        self.keep_up(d, now);
    }

    fn composer_list(&mut self, ui: &mut Ui, d: &mut Draft, now: &mut Now, height: f32, add: bool) {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), icon::HIT),
            Layout::left_to_right(Align::Center),
            |ui| {
                let folder = d.list.current().folder.clone();
                let mut chosen = None;
                let mut browse = false;
                let r = dropdown(ui, "Add", 72.0, None, |ui| {
                    if Choice::new("Same folder").show(ui).clicked() {
                        chosen = Some(folder);
                    }
                    if let Some(dir) = self.known_folders(ui) {
                        chosen = Some(dir);
                    }
                    browse = Choice::new("Browse folders").show(ui).clicked();
                });
                if add {
                    Popup::open_id(ui.ctx(), r.id.with("popup"));
                }
                if let Some(dir) = chosen {
                    d.list.add(dir);
                    d.name_next = true;
                }
                if browse {
                    self.browse(None);
                }
                if icon_button(ui, Icon::Copy, "Duplicate this entry (Ctrl+D)").clicked() {
                    d.list.duplicate();
                    d.name_next = true;
                }
                let more = icon_button(ui, Icon::More, "More actions");
                menu(&more, |ui| {
                    let (at, last) = (d.list.at, d.list.entries.len() - 1);
                    let shortcut = |s: &str| Some(s.to_owned());
                    let first = (at == 0).then_some("This is the first entry");
                    if Choice::new("Move up").shortcut(shortcut("Alt+Up")).blocked(first).show(ui).clicked() {
                        d.list.shift(-1);
                    }
                    let end = (at == last).then_some("This is the last entry");
                    if Choice::new("Move down").shortcut(shortcut("Alt+Down")).blocked(end).show(ui).clicked()
                    {
                        d.list.shift(1);
                    }
                    let only = (last == 0).then_some("There is only one entry");
                    if Choice::new("Remove").shortcut(shortcut("Delete")).blocked(only).show(ui).clicked() {
                        remove(d);
                    }
                    ui.separator();
                    d.board.save |= Choice::new("Save all as template").show(ui).clicked();
                });
            },
        );
        let height = height - icon::HIT - space::S;
        self.keep_up(d, now);
        let count = d.list.entries.len();
        scroll(ui, "entries", Rangef::new(height, height), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in 0..count {
                let on = i == d.list.at;
                let r = row(ui, ROW, on, || now.names[i].clone(), None);
                draw(ui, r.rect, i, &d.list.entries[i], now);
                if on && std::mem::take(&mut d.board.row_next) {
                    r.request_focus();
                }
                d.board.on_row |= r.has_focus();
                if r.clicked() {
                    d.list.at = i;
                    // Enter goes on to the name. After a click the keys of the list work.
                    d.name_next = by_key(&r);
                    d.board.row_next = !d.name_next;
                }
            }
        });
    }

    /// Entries of a menu for the favorite folders, then for those of other terminals.
    pub(super) fn known_folders(&self, ui: &mut Ui) -> Option<String> {
        let mut chosen = None;
        let recent = self.recent_folders();
        let others =
            recent.iter().filter(|d| !self.settings.is_favorite(d)).map(|d| (d.display().to_string(), d));
        let favorites = self.settings.favorites.iter().map(|d| (self.settings.favorite_label(d), d));
        for (label, dir) in favorites.chain(others) {
            if Choice::new(&label).show(ui).clicked() {
                chosen = Some(dir.display().to_string());
            }
        }
        chosen
    }

    fn composer_places(&mut self, ui: &mut Ui, d: &mut Draft, now: &Now, height: f32) {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), icon::HIT),
            Layout::right_to_left(Align::Center),
            |ui| {
                let moved = d.list.entries.iter().any(|e| e.at.is_some());
                let blocked = (!moved).then_some("Orbit has chosen these places");
                if Button::quiet("Reset")
                    .tip("Lets Orbit choose all places")
                    .blocked(blocked)
                    .show(ui)
                    .clicked()
                {
                    d.list.entries.iter_mut().for_each(|e| e.at = None);
                }
                let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
                let font = theme::semibold(size::BODY);
                let words = if height > PREVIEW { "Drag to move" } else { "Positions" };
                text(ui.painter(), rect.left_center(), words, font, theme::SECONDARY, rect.width());
            },
        );
        let size = vec2(ui.available_width(), height);
        let (view, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
        r.widget_info(|| WidgetInfo::labeled(Role::Image, true, "Positions of the new terminals"));
        let Some(around) = bounds(now.places.iter().copied()) else { return };
        let wide = now.places.iter().map(|p| p.w).fold(0.0, f64::max);
        let area = d.board.held.map_or_else(|| around.expanded(wide / 2.0), |h| h.area);
        let scale = (f64::from(view.width()) / area.w).min(f64::from(view.height()) / area.h);
        let (middle, center) = (area.center(), view.center());
        let to_view = |r: &Rect| {
            let c = r.center();
            let at = vec2(((c.x - middle.x) * scale) as f32, ((c.y - middle.y) * scale) as f32);
            eframe::egui::Rect::from_center_size(
                center + at,
                vec2((r.w * scale) as f32, (r.h * scale) as f32),
            )
        };
        let to_world = |p: eframe::egui::Pos2| {
            let v = p - center;
            point(middle.x + f64::from(v.x) / scale, middle.y + f64::from(v.y) / scale)
        };

        let count = now.places.len();
        if r.is_pointer_button_down_on() && d.board.held.is_none() {
            let at = ui.input(|i| i.pointer.press_origin()).map(to_world);
            if let Some((p, i)) =
                at.and_then(|p| Some((p, (0..count).rev().find(|i| now.places[*i].contains(p))?)))
            {
                let c = now.places[i].center();
                d.list.at = i;
                // For the arrows.
                r.request_focus();
                d.board.held = Some(Held { key: d.list.entries[i].key, area, grip: (p.x - c.x, p.y - c.y) });
            }
        }
        let mut lifted = None;
        let held = d.board.held.and_then(|h| Some((h, d.list.entries.iter().position(|e| e.key == h.key)?)));
        if let Some((h, i)) = held {
            let to = r.interact_pointer_pos().map(to_world).map(|p| point(p.x - h.grip.0, p.y - h.grip.1));
            if r.dragged() {
                lifted = to.map(|to| (i, to));
            }
            if let (true, Some(to)) = (r.drag_stopped(), to) {
                self.drop_entry(d, now, i, to);
            }
        }
        if !r.is_pointer_button_down_on() {
            d.board.held = None;
        }
        if r.has_focus() {
            let arrows =
                EventFilter { horizontal_arrows: true, vertical_arrows: true, ..EventFilter::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, arrows));
            for (key, way) in [
                (Key::ArrowLeft, (-1.0, 0.0)),
                (Key::ArrowRight, (1.0, 0.0)),
                (Key::ArrowUp, (0.0, -1.0)),
                (Key::ArrowDown, (0.0, 1.0)),
            ] {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, key))
                    && let Some(to) = next_to(&now.places, d.list.at, way, &now.taken)
                {
                    d.pin(&now.places);
                    d.list.current_mut().at = Some(to.center());
                }
            }
        }

        let p = ui.painter().with_clip_rect(view.intersect(ui.clip_rect()));
        p.rect_filled(view, radius::CONTROL, theme::CANVAS);
        for t in &now.taken {
            p.rect_filled(to_view(t), radius::MARK, theme::HOVER);
        }
        let current = d.list.at;
        // The current one last, over the others while it is dragged.
        for i in (0..count).filter(|i| *i != current).chain([current]) {
            let place = match lifted {
                Some((held, c)) if i == held => {
                    let r = now.places[i];
                    Rect::new(c.x - r.w / 2.0, c.y - r.h / 2.0, r.w, r.h)
                }
                _ => now.places[i],
            };
            let place = to_view(&place);
            let edge = if i == current {
                line(ui.ctx(), border::STATE, theme::SELECTED)
            } else {
                line(ui.ctx(), border::NORMAL, theme::BORDER_HOVER)
            };
            p.rect(place, radius::MARK, theme::RAISED, edge, StrokeKind::Inside);
            let font = theme::ui_font(size::CAPTION);
            p.text(place.center(), Align2::CENTER_CENTER, i + 1, font, theme::TEXT);
        }
        let edge = line(ui.ctx(), border::NORMAL, theme::BORDER);
        ui.painter().rect_stroke(view, radius::CONTROL, edge, StrokeKind::Inside);
    }
}

fn draw(ui: &Ui, rect: eframe::egui::Rect, i: usize, e: &Entry, now: &Now) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter();
    let (first, second) = (rect.top() + 15.0, rect.top() + 31.0);
    let caption = theme::ui_font(size::CAPTION);
    p.text(pos2(rect.left() + space::M, first), Align2::CENTER_CENTER, i + 1, caption, theme::SECONDARY);
    let kind = if e.kind == Type::Claude { Icon::Claude } else { Icon::Shell };
    let left = rect.left() + space::XL;
    sign(p, pos2(left, first), kind, theme::SECONDARY);
    let left = left + icon::TEXT + space::S;
    let mut right = rect.right() - space::S;
    if let Some(worst) = now.problems[i].first() {
        right -= icon::TEXT;
        let (icon, color) =
            if worst.blocks { (Icon::Alert, theme::ERROR) } else { (Icon::Layers, theme::WAITING) };
        sign(p, pos2(right, first), icon, color);
        right -= space::S;
    }
    text(p, pos2(left, first), &now.names[i], theme::ui_font(size::BODY), theme::TEXT, right - left);
    let folder = e.dir().and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned()));
    let model = Some(e.model.trim().to_owned()).filter(|m| e.kind == Type::Claude && !m.is_empty());
    // Without a name of its own, the entry is called by its role.
    let role = Some(e.role.trim().to_owned()).filter(|r| !r.is_empty() && *r != e.shown_name());
    let more: Vec<String> = [folder, model, role].into_iter().flatten().collect();
    let more = more.join(" · ");
    let width: Vec2 = rect.right_bottom() - pos2(left, second);
    text(p, pos2(left, second), &more, theme::ui_font(size::SMALL), theme::SECONDARY, width.x - space::S);
}
