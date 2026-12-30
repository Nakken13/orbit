//! Context menus of the canvas, terminals and groups.

use eframe::egui::{self, RichText, Sense, Ui, Vec2};

use crate::app::canvas::Menu;
use crate::app::dialogs::Dialog;
use crate::app::widgets::line;
use crate::app::{App, Live, Start};
use crate::geometry::{self as geo, Arrange};
use crate::model::Kind;
use crate::settings::Action;
use crate::theme::{self, border};

impl App {
    pub(in crate::app) fn context_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(200.0);
        match self.canvas.menu.clone() {
            Menu::Canvas => self.canvas_menu(ui),
            Menu::Session(id) => self.session_menu(ui, &id),
            Menu::Group(id) => self.group_menu(ui, &id),
        }
    }

    fn item(&mut self, ui: &mut Ui, a: Action) {
        let mut b = egui::Button::new(a.label());
        if let Some(s) = self.settings.shortcut(a) {
            b = b.shortcut_text(RichText::new(s.to_string()).color(theme::SECONDARY));
        }
        if ui.add(b).clicked() {
            self.actions.push(a);
        }
    }

    fn canvas_menu(&mut self, ui: &mut Ui) {
        self.item(ui, Action::NewTerminal);
        self.item(ui, Action::FitAll);
        ui.menu_button("Arrange all", |ui| {
            for (l, how) in [
                ("Balanced", Arrange::Balanced),
                ("Grid", Arrange::Grid),
                ("Row", Arrange::Horizontal),
                ("Column", Arrange::Vertical),
            ] {
                if ui.button(l).clicked() {
                    self.selection.clear();
                    self.selected_group = None;
                    self.arrange(how);
                }
            }
        });
        ui.separator();
        self.item(ui, Action::Undo);
        self.item(ui, Action::Redo);
    }

    fn session_menu(&mut self, ui: &mut Ui, id: &str) {
        let Some(s) = self.doc.current().session(id).cloned() else { return };
        let running = self.live.get(id).is_some_and(Live::running);
        if running {
            self.active = Some(id.to_owned());
            self.item(ui, Action::Copy);
            self.item(ui, Action::Paste);
            if ui.button("Select all").clicked()
                && let Some(t) = self.terminal(id)
            {
                t.select_all();
            }
            self.item(ui, Action::FindInTerminal);
            ui.separator();
        }
        self.item(ui, Action::FocusTerminal);
        if ui.button("Rename").clicked() {
            self.dialog = Some(Dialog::rename_session(&s));
        }
        self.item(ui, Action::Duplicate);
        if let Some(d) = s.cwd.clone() {
            if ui.button("New terminal in this folder").clicked() {
                self.open_new_in(d.clone(), Kind::PowerShell, None);
            }
            ui.menu_button("Folder", |ui| {
                if ui.button("Open in Explorer").clicked() {
                    self.open_folder(id);
                }
                if ui.button("Open in VS Code").clicked() && !crate::platform::shell::open_in_vscode(&d) {
                    self.error("VS Code was not found");
                }
                if ui.button("Copy path").clicked() {
                    self.set_clipboard(d.display().to_string());
                }
                if self.git.get(&d).is_some() && ui.button("Git worktrees").clicked() {
                    self.open_worktrees(id, &d);
                }
            });
        }
        ui.menu_button("Layout", |ui| {
            if ui.button("Bring to front").clicked() {
                self.doc.current_mut().raise(id);
                self.touch();
            }
            if ui.button("Send to back").clicked() {
                self.doc.current_mut().lower(id);
                self.touch();
            }
            if self.selection.len() > 1 {
                ui.separator();
                type Align = fn(&mut geo::Rect, &geo::Rect);
                let options: [(&str, Align); 6] = [
                    ("Align left", |r, b| r.x = b.x),
                    ("Align centre", |r, b| r.x = b.center().x - r.w / 2.0),
                    ("Align right", |r, b| r.x = b.right() - r.w),
                    ("Align top", |r, b| r.y = b.y),
                    ("Align middle", |r, b| r.y = b.center().y - r.h / 2.0),
                    ("Align bottom", |r, b| r.y = b.bottom() - r.h),
                ];
                for (l, f) in options {
                    if ui.button(l).clicked() {
                        self.align(f);
                    }
                }
            }
        });
        self.item(ui, Action::Group);
        ui.separator();
        if s.kind.is_claude() && !running {
            if s.conversation.is_some() && ui.button("Resume conversation").clicked() {
                self.start(id, Start::Resume);
            }
            if ui.button("Choose a conversation").clicked() {
                self.start(id, Start::Pick);
            }
        }
        if !running && ui.button("Start new").clicked() {
            self.start(id, Start::Fresh);
        }
        if running && ui.button(RichText::new("End all its processes").color(theme::DANGER)).clicked() {
            self.dialog = Some(Dialog::Kill(id.to_owned()));
        }
        self.item(ui, Action::CloseTerminal);
    }

    fn group_menu(&mut self, ui: &mut Ui, id: &str) {
        let Some(g) = self.doc.current().group(id).cloned() else { return };
        if ui.button("Focus group").clicked() {
            self.focus_group(id);
        }
        if ui.button(if g.collapsed { "Expand" } else { "Collapse" }).clicked() {
            self.toggle_group(id);
        }
        if ui.button("New terminal in this group").clicked() {
            self.open_new(Some(id.to_owned()));
        }
        ui.separator();
        if ui.button("Rename").clicked() {
            self.dialog = Some(Dialog::rename_group(&g));
        }
        ui.menu_button("Accent", |ui| {
            ui.horizontal(|ui| {
                for (i, c) in theme::ACCENTS.iter().enumerate() {
                    let (rect, r) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                    ui.painter().circle_filled(rect.center(), 8.0, *c);
                    if g.accent == Some(i as u8) || r.hovered() {
                        let ring = line(ui.ctx(), border::NORMAL, theme::TEXT);
                        ui.painter().circle_stroke(rect.center(), 10.0, ring);
                    }
                    if r.on_hover_text(format!("Accent {}", i + 1)).clicked()
                        && let Some(g) = self.doc.current_mut().group_mut(id)
                    {
                        g.accent = Some(i as u8);
                        self.touch();
                    }
                }
            });
            if ui.button("No accent").clicked()
                && let Some(g) = self.doc.current_mut().group_mut(id)
            {
                g.accent = None;
                self.touch();
            }
        });
        if ui.button("Set project folder").clicked() {
            self.dialog = Some(Dialog::GroupFolder(id.to_owned()));
            self.pick_folder();
        }
        if ui.button("Duplicate configuration").clicked() {
            self.duplicate_group(&g);
        }
        ui.separator();
        if ui.button("Ungroup").clicked() {
            self.edit_layout(|w| {
                for s in w.sessions.iter_mut().filter(|s| s.group.as_deref() == Some(id)) {
                    s.group = None;
                }
                w.groups.retain(|g| g.id != id);
            });
            self.selected_group = None;
        }
        if ui.button("Close its terminals").clicked() {
            let ids = self.doc.current().members(id).map(|s| s.id.clone()).collect();
            self.request_close(ids);
        }
    }
}
