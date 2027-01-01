//! The list of templates, with what the chosen one holds and the folder to open it in.

use std::path::PathBuf;

use eframe::egui::{Align, Context, Event, Key, Label, Layout, Modifiers, Rangef, RichText, Ui, pos2, vec2};

use super::super::dialog::{FOOTER, Room, column, small};
use super::super::facts::Facts;
use super::save::Save;
use super::{Next, View, cleaned, holds, pressed, same_name};
use crate::app::App;
use crate::app::controls::{
    Blocked, Button, Entry as Choice, answer, by_key, icon_button, menu, row, scroll,
};
use crate::app::dialogs::{Dialog, modal};
use crate::app::widgets::text;
use crate::icons::Icon;
use crate::model::{Folders, Template, Workspace, numbered};
use crate::platform::shell::open_directory;
use crate::theme::{self, icon, size, space};

const ROW: f32 = 44.0;
const BUILT_IN: &str = "Duplicate this example to change it";

pub(super) struct Browse {
    /// The example comes after the last template.
    pub(super) at: usize,
    pub(super) base: String,
    /// The folder was chosen by the user, for whatever template comes next.
    pub(super) typed: bool,
    /// The folder was proposed for this template.
    pub(super) proposed: Option<usize>,
    pub(super) workspace: String,
    /// Terminals whose folder does not exist go to the base folder.
    pub(super) flat: bool,
    pub(super) rename: Option<Rename>,
    /// Beside the title, with a folder to open.
    pub(super) said: Option<(String, Option<PathBuf>)>,
    pub(super) folders: Facts<PathBuf, bool>,
    /// The window had the keyboard in the last frame.
    pub(super) focused: bool,
    /// Open was pressed before the answer about the folder.
    pub(super) opening: bool,
    /// A row had the keyboard in the last frame.
    pub(super) on_row: bool,
    pub(super) row_next: bool,
    pub(super) base_next: bool,
    /// The row that was last brought into view.
    pub(super) in_view: Option<usize>,
}

pub(super) struct Rename {
    pub(super) typed: String,
    /// The field was given the keyboard.
    pub(super) begun: bool,
}

impl Browse {
    pub(super) fn new(at: usize) -> Self {
        Self {
            at,
            base: String::new(),
            typed: false,
            proposed: None,
            workspace: String::new(),
            flat: false,
            rename: None,
            said: None,
            folders: Facts::new(|dir| dir.is_dir()),
            focused: true,
            opening: false,
            on_row: false,
            row_next: false,
            base_next: false,
            in_view: None,
        }
    }

    pub(super) fn select(&mut self, at: usize) {
        if self.at != at {
            self.at = at;
            self.changed();
            self.rename = None;
            self.said = None;
            self.workspace.clear();
        }
    }

    /// The chosen template is another one, or has other content.
    pub(super) fn changed(&mut self) {
        self.proposed = None;
        self.flat = false;
        self.opening = false;
    }

    pub(super) fn set_base(&mut self, dir: String) {
        self.base = dir;
        self.typed = true;
        self.flat = false;
        self.opening = false;
    }
}

impl App {
    pub(super) fn browse_templates(&mut self, ctx: &Context, b: &mut Browse) -> Next {
        let example = Template::example();
        let last = self.doc.templates.len();
        let focused = ctx.input(|i| i.focused);
        if focused && !b.focused {
            b.folders.again();
        }
        b.focused = focused;
        // Whatever the user does next ends the wait for the answer, which could be long.
        b.opening &= !ctx.input(|i| i.events.iter().any(acts));
        self.template_keys(ctx, b);
        b.select(b.at.min(last));
        let t = self.doc.templates.get(b.at).unwrap_or(&example).clone();
        if !b.typed && b.proposed != Some(b.at) {
            b.base = match t.folders() {
                Folders::Under(root) => root.display().to_string(),
                Folders::Asked => self.likely_folder(None).display().to_string(),
                Folders::Fixed => String::new(),
            };
            b.proposed = Some(b.at);
        }
        let now = b.look(ctx, &t);
        let base = now.base.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|_| !now.fixed);
        let name = base.map_or_else(|| t.name.clone(), |base| format!("{base} · {}", t.name));
        let name = numbered(&name, |n| self.doc.workspaces.iter().any(|w| w.name == n));
        let renaming = b.rename.is_some();
        let screen = ctx.content_rect().size();
        let (width, room) = Room::of(screen);
        let mut next = Next::Stay;
        let ((open, close), dismissed) = modal(ctx, width, |ui| {
            self.templates_title(ui, b);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::L;
                column(ui, vec2(room.list, room.body), |ui| {
                    if let Some(view) = self.templates_list(ui, b, &example, room.body) {
                        next = view;
                    }
                });
                column(ui, vec2(ui.available_width(), room.body), |ui| {
                    self.template_details(ui, b, &t, &now, &name, room);
                });
            });
            ui.add_space(space::XS);
            footer(ui, now.blocked, b.opening, room)
        });
        b.folders.sweep();
        b.opening = (b.opening || open) && now.blocked.is_none() && !(close || dismissed);
        if b.opening && !now.unknown {
            let mut w = t.open_in(&now.base);
            if b.flat {
                let gone = |dir: &Option<PathBuf>| dir.as_ref().is_some_and(|d| now.missing.contains(d));
                let sessions = w.sessions.iter_mut().map(|s| &mut s.cwd);
                for dir in sessions.chain(w.groups.iter_mut().map(|g| &mut g.dir)).filter(|d| gone(d)) {
                    *dir = Some(now.base.clone());
                }
            }
            w.name = cleaned(&b.workspace, &name);
            self.open_workspace(w);
            return Next::Close;
        }
        // Another dialog was opened, which comes back here.
        if self.dialog.is_some() {
            return Next::Close;
        }
        if dismissed && renaming {
            return Next::Stay;
        }
        if close || dismissed { Next::Close } else { next }
    }

    fn template_keys(&mut self, ctx: &Context, b: &mut Browse) {
        if b.rename.is_some() {
            return;
        }
        for (key, by) in [(Key::ArrowUp, -1), (Key::ArrowDown, 1)] {
            if pressed(ctx, Modifiers::NONE, key) {
                b.select(b.at.saturating_add_signed(by).min(self.doc.templates.len()));
                b.row_next = b.on_row;
                // egui has already read the arrow, and would go to another control after this frame.
                ctx.memory_mut(|m| m.move_focus(eframe::egui::FocusDirection::None));
            }
        }
        if pressed(ctx, Modifiers::CTRL, Key::D) {
            self.duplicate_template(b);
        }
        if pressed(ctx, Modifiers::NONE, Key::F2) {
            self.begin_rename(b);
        }
        if b.on_row && pressed(ctx, Modifiers::NONE, Key::Delete) && b.at < self.doc.templates.len() {
            self.dialog = Some(Dialog::DeleteTemplate(b.at));
        }
    }

    fn begin_rename(&self, b: &mut Browse) {
        let t = self.doc.templates.get(b.at);
        b.rename = t.map(|t| Rename { typed: t.name.clone(), begun: false });
    }

    /// Why the name that is being typed cannot be the one of the chosen template.
    pub(super) fn name_refused(&self, b: &Browse) -> Option<&'static str> {
        let typed = &b.rename.as_ref()?.typed;
        if typed.trim().is_empty() {
            return Some("Enter a name");
        }
        let mut others = self.doc.templates.iter().enumerate().filter(|(i, _)| *i != b.at);
        others.any(|(_, t)| same_name(&t.name, typed)).then_some("Another template has this name")
    }

    /// Takes the name that was typed, unless it is refused.
    pub(super) fn end_rename(&mut self, b: &mut Browse) {
        let refused = self.name_refused(b).is_some();
        if let Some(rename) = b.rename.take()
            && let Some(t) = self.doc.templates.get_mut(b.at)
            && !refused
        {
            t.name = cleaned(&rename.typed, &t.name);
            self.touch();
        }
    }

    fn duplicate_template(&mut self, b: &mut Browse) {
        self.end_rename(b);
        let from = self.doc.templates.get(b.at).cloned().unwrap_or_else(Template::example);
        // The copy of a copy counts on: "Team 3" and not "Team 2 2".
        let number = |n: &&str| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
        let base = from.name.rsplit_once(' ').filter(|(_, n)| number(n)).map_or(&*from.name, |b| b.0);
        // The example has its name too, although it is not in the list.
        let name = numbered(base, |n| {
            same_name(n, base) || self.doc.templates.iter().any(|t| same_name(&t.name, n))
        });
        let at = (b.at + 1).min(self.doc.templates.len());
        self.doc.templates.insert(at, Template { name, ..from });
        b.select(at);
        b.said = Some(("Duplicated".into(), None));
        self.touch();
    }

    fn templates_title(&self, ui: &mut Ui, b: &Browse) {
        let line = vec2(ui.available_width(), icon::HIT);
        ui.allocate_ui_with_layout(line, Layout::left_to_right(Align::Center), |ui| {
            let words = RichText::new("Templates");
            ui.label(words.font(theme::semibold(size::TITLE)).color(theme::TEXT));
            let rest = vec2(ui.available_width(), icon::HIT);
            ui.allocate_ui_with_layout(rest, Layout::right_to_left(Align::Center), |ui| {
                let Some((words, folder)) = &b.said else { return };
                if let Some(dir) = folder
                    && Button::quiet("Open folder").show(ui).clicked()
                {
                    open_directory(dir);
                }
                ui.add(Label::new(small(words)).truncate());
            });
        });
    }

    fn templates_list(
        &mut self,
        ui: &mut Ui,
        b: &mut Browse,
        example: &Template,
        height: f32,
    ) -> Option<Next> {
        let mut next = None;
        let own = b.at < self.doc.templates.len();
        let line = vec2(ui.available_width(), icon::HIT);
        ui.allocate_ui_with_layout(line, Layout::left_to_right(Align::Center), |ui| {
            let tip = "Reads a template from a file and shows it before it is added";
            if Button::new("Import").tip(tip).at_least(vec2(72.0, icon::HIT)).show(ui).clicked() {
                self.read_template(None);
            }
            if icon_button(ui, Icon::Copy, "Duplicate this template (Ctrl+D)").clicked() {
                self.duplicate_template(b);
            }
            let more = icon_button(ui, Icon::More, "More actions");
            menu(&more, |ui| {
                let blocked: Blocked<'_> = (!own).then_some(BUILT_IN);
                let shortcut = |s: &str| Some(s.to_owned());
                if Choice::new("Rename").shortcut(shortcut("F2")).blocked(blocked).show(ui).clicked() {
                    self.begin_rename(b);
                }
                let w = self.doc.current();
                let update = format!("Update from {}", w.name);
                if Choice::new(&update).blocked(blocked.or(nothing_in(w))).show(ui).clicked() {
                    let save = Save::update(b.at, &self.doc.templates[b.at], w.clone());
                    next = Some(Next::Go(View::Save(Box::new(save))));
                }
                if Choice::new("Export").show(ui).clicked() {
                    self.write_template(self.doc.templates.get(b.at).unwrap_or(example).clone(), None);
                }
                ui.separator();
                if Choice::new("Delete").shortcut(shortcut("Delete")).blocked(blocked).show(ui).clicked() {
                    self.dialog = Some(Dialog::DeleteTemplate(b.at));
                }
            });
        });
        let height = height - icon::HIT - space::S;
        let count = self.doc.templates.len();
        b.on_row = false;
        scroll(ui, "templates", Rangef::new(height, height), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in 0..=count {
                let t = self.doc.templates.get(i).unwrap_or(example);
                let r = row(ui, ROW, i == b.at, || t.name.clone(), None);
                if ui.is_rect_visible(r.rect) {
                    let (p, left) = (ui.painter(), r.rect.left() + space::S);
                    let room = r.rect.width() - 2.0 * space::S;
                    let (first, second) = (r.rect.top() + 15.0, r.rect.top() + 31.0);
                    text(p, pos2(left, first), &t.name, theme::ui_font(size::BODY), theme::TEXT, room);
                    let words = if i == count { format!("Built in · {}", holds(t)) } else { holds(t) };
                    let font = theme::ui_font(size::SMALL);
                    text(p, pos2(left, second), &words, font, theme::SECONDARY, room);
                }
                if i == b.at && std::mem::take(&mut b.row_next) {
                    r.request_focus();
                }
                if i == b.at && b.in_view.replace(i) != Some(i) {
                    r.scroll_to_me(None);
                }
                b.on_row |= r.has_focus();
                if r.clicked() {
                    // The list comes before the field, which is gone once another one is chosen.
                    self.end_rename(b);
                    b.select(i);
                    // Enter goes on to the folder. After a click the keys of the list work.
                    b.base_next = by_key(&r);
                    b.row_next = !b.base_next;
                }
            }
        });
        next
    }
}

pub(in crate::app) fn nothing_in(w: &Workspace) -> Blocked<'static> {
    w.is_empty().then_some("This workspace is empty")
}

fn acts(e: &Event) -> bool {
    matches!(
        e,
        Event::Key { pressed: true, .. }
            | Event::PointerButton { pressed: true, .. }
            | Event::Text(_)
            | Event::Paste(_)
    )
}

/// Returns whether Open and Close were pressed.
fn footer(ui: &mut Ui, blocked: Blocked<'_>, opening: bool, room: Room) -> (bool, bool) {
    let line = vec2(ui.available_width(), FOOTER);
    let content = |ui: &mut Ui| {
        let open = answer(ui, "Open workspace", blocked);
        let close = Button::new("Close").show(ui).clicked();
        let words = match (opening, room.narrow) {
            (true, _) => "Looking for the folder",
            (_, true) => "Nothing starts yet.",
            _ => "Nothing starts until you press Start all.",
        };
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.add(Label::new(small(words)).truncate());
        });
        (open, close)
    };
    ui.allocate_ui_with_layout(line, Layout::right_to_left(Align::Center), content).inner
}
