//! Menus and their entries.

use eframe::egui::containers::menu::{MenuState, SubMenu};
use eframe::egui::{
    Id, Key, Modifiers, Popup, Pos2, Rect, Response, Role, SetOpenCommand, Ui, UiKind, Vec2, WidgetInfo,
    pos2, vec2,
};

use super::{Blocked, Kind, Look, State, by_key, explain, place};
use crate::app::widgets::{measure, text};
use crate::icons::{self, Icon};
use crate::theme::{self, icon, size, space};

pub struct Entry<'a> {
    label: &'a str,
    shortcut: Option<String>,
    danger: bool,
    /// Shown as open: its own menu is beside it.
    open: bool,
    more: bool,
    chosen: Option<bool>,
    blocked: Blocked<'a>,
}

impl<'a> Entry<'a> {
    pub fn new(label: &'a str) -> Self {
        Self { label, shortcut: None, danger: false, open: false, more: false, chosen: None, blocked: None }
    }

    pub fn shortcut(self, shortcut: Option<String>) -> Self {
        Self { shortcut, ..self }
    }

    /// Ends or deletes something.
    pub fn danger(self) -> Self {
        Self { danger: true, ..self }
    }

    /// One of several values; a check marks the current one.
    pub fn chosen(self, chosen: bool) -> Self {
        Self { chosen: Some(chosen), ..self }
    }

    pub fn blocked(self, blocked: Blocked<'a>) -> Self {
        Self { blocked, ..self }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let (font, small) = (theme::ui_font(size::BODY), theme::ui_font(size::SMALL));
        let p = ui.painter();
        let keys = self.shortcut.as_deref().unwrap_or_default();
        let after = match (keys, self.more || self.chosen.is_some()) {
            ("", false) => 0.0,
            ("", true) => space::L + icon::TEXT,
            (keys, _) => space::XL + measure(p, keys, small.clone()),
        };
        let words = measure(p, self.label, font.clone());
        let r = place(ui, vec2(2.0 * space::S + words + after, icon::HIT), self.blocked);
        let rect = r.rect;
        if ui.is_rect_visible(rect) {
            let s = State::of(ui, &r, self.open);
            let mut look = Look::of(Kind::Entry, s);
            if self.danger && !s.disabled {
                look.ink = theme::DANGER;
            }
            let p = ui.painter();
            look.paint(p, rect);
            let y = rect.center().y;
            text(p, pos2(rect.left() + space::S, y), self.label, font, look.ink, words + 1.0);
            let right = rect.right() - space::S;
            let quiet = if s.disabled { look.ink } else { theme::SECONDARY };
            text(p, pos2(right - measure(p, keys, small.clone()), y), keys, small, quiet, after);
            let sign = match (self.more, self.chosen) {
                (true, _) => Some((Icon::ChevronRight, quiet)),
                (_, Some(true)) => Some((Icon::Check, look.ink)),
                _ => None,
            };
            if let Some((sign, color)) = sign {
                let at = pos2(right - icon::TEXT / 2.0, y);
                icons::draw(p, sign, Rect::from_center_size(at, Vec2::splat(icon::TEXT)), color);
            }
        }
        r.widget_info(|| match self.chosen {
            Some(on) => WidgetInfo::selected(Role::MenuItemRadio, r.enabled(), on, self.label),
            None => WidgetInfo::labeled(Role::MenuItem, r.enabled(), self.label),
        });
        if !self.more {
            close_after_key(ui, &r);
        }
        explain(ui, r, "", self.blocked)
    }
}

fn pressed() -> Id {
    Id::unique("entry pressed with a key")
}

/// By itself egui closes a menu only at a click of the pointer.
pub(super) fn close_after_key(ui: &Ui, r: &Response) {
    if r.clicked() && by_key(r) {
        ui.close_kind(UiKind::Menu);
        ui.data_mut(|d| d.insert_temp(pressed(), true));
    }
}

/// Entries touch, so the pointer is always on one of them.
fn spacing(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
}

fn open(popup: Popup<'_>, opener: &Response, after_key: impl FnOnce(), content: impl FnOnce(&mut Ui)) {
    let was_open = popup.is_open();
    popup.show(|ui| {
        spacing(ui);
        content(ui);
    });
    if was_open {
        // It closed the menu, and must not close what is under it as well.
        opener.ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    }
    if opener.ctx.data_mut(|d| d.remove_temp::<bool>(pressed())).is_some() {
        after_key();
    }
}

/// Menu that a button opens and closes. The button has the keyboard again after a choice with a key.
pub fn menu(button: &Response, content: impl FnOnce(&mut Ui)) {
    open(Popup::menu(button), button, || button.request_focus(), content);
}

/// Menu of a right click.
pub fn context_menu(r: &Response, content: impl FnOnce(&mut Ui)) {
    open(Popup::context_menu(r), r, || r.ctx.memory_mut(|m| m.stop_text_input()), content);
}

/// Menu at a place, opened `now` or left as it is. Tells whether it is open.
pub fn menu_at(r: &Response, at: Pos2, now: bool, content: impl FnOnce(&mut Ui)) -> bool {
    let id = r.id.with("menu at");
    let command = now.then_some(SetOpenCommand::Bool(true));
    let popup = Popup::menu(r).id(id).open_memory(command).at_position(at);
    // An entry that starts an edit has given the keyboard away already.
    open(popup, r, || {}, content);
    Popup::is_id_open(&r.ctx, id)
}

/// Entry with a menu of its own beside it.
pub fn submenu(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    // Same as the identity of the entry that comes next.
    let id = SubMenu::id_from_widget_id(ui.next_auto_id());
    let open = MenuState::from_ui(ui, |state, _| state.open_item == Some(id));
    let r = Entry { open, more: true, ..Entry::new(label) }.show(ui);
    SubMenu::new().show(ui, &r, |ui| {
        spacing(ui);
        content(ui);
    });
}
