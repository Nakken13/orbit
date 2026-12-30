//! Context menus of the canvas, terminals and groups.

use eframe::egui::Ui;

use crate::app::canvas::Menu;
use crate::app::controls::{Entry, submenu, swatch};
use crate::app::dialogs::Dialog;
use crate::app::{App, Live, Start};
use crate::geometry::{self as geo, Arrange};
use crate::model::Kind;
use crate::settings::Action;
use crate::theme;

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
        let shortcut = self.settings.shortcut(a).map(|s| s.to_string());
        if Entry::new(a.label()).shortcut(shortcut).show(ui).clicked() {
            self.actions.push(a);
        }
    }

    fn canvas_menu(&mut self, ui: &mut Ui) {
        self.item(ui, Action::NewTerminal);
        self.item(ui, Action::FitAll);
        self.item(ui, Action::FitSelection);
        submenu(ui, "Arrange all", |ui| {
            for (l, how) in [
                ("Balanced", Arrange::Balanced),
                ("Grid", Arrange::Grid),
                ("Row", Arrange::Horizontal),
                ("Column", Arrange::Vertical),
            ] {
                if Entry::new(l).show(ui).clicked() {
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
            // Its menu keeps the keyboard.
            self.active = Some(id.to_owned());
            self.item(ui, Action::Copy);
            self.item(ui, Action::Paste);
            if Entry::new("Select all").show(ui).clicked()
                && let Some(t) = self.terminal(id)
            {
                t.select_all();
            }
            self.item(ui, Action::FindInTerminal);
            ui.separator();
        }
        self.item(ui, Action::FocusTerminal);
        self.item(ui, Action::Inspector);
        if Entry::new("Rename").show(ui).clicked() {
            self.dialog = Some(Dialog::rename_session(&s));
        }
        self.item(ui, Action::Duplicate);
        if let Some(d) = s.cwd.clone() {
            if Entry::new("New terminal in this folder").show(ui).clicked() {
                self.open_new_in(d.clone(), Kind::PowerShell, None);
            }
            submenu(ui, "Folder", |ui| {
                if Entry::new("Open in Explorer").show(ui).clicked() {
                    self.open_folder(id);
                }
                if Entry::new("Open in VS Code").show(ui).clicked() {
                    self.open_in_vscode(&d);
                }
                if Entry::new("Copy path").show(ui).clicked() {
                    self.set_clipboard(d.display().to_string());
                }
                if self.git.get(&d).is_some() && Entry::new("Git worktrees").show(ui).clicked() {
                    self.open_worktrees(id, &d);
                }
            });
        }
        submenu(ui, "Layout", |ui| {
            if Entry::new("Bring to front").show(ui).clicked() {
                self.doc.current_mut().raise(id);
                self.touch();
            }
            if Entry::new("Send to back").show(ui).clicked() {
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
                    if Entry::new(l).show(ui).clicked() {
                        self.align(f);
                    }
                }
            }
        });
        self.item(ui, Action::Group);
        ui.separator();
        if s.kind.is_claude() && !running {
            if s.conversation.is_some() && Entry::new("Resume conversation").show(ui).clicked() {
                self.start(id, Start::Resume);
            }
            if Entry::new("Choose a conversation").show(ui).clicked() {
                self.start(id, Start::Pick);
            }
        }
        if !running && Entry::new("Start new").show(ui).clicked() {
            self.start(id, Start::Fresh);
        }
        if running && Entry::new("End all its processes").danger().show(ui).clicked() {
            self.dialog = Some(Dialog::Kill(id.to_owned()));
        }
        self.item(ui, Action::CloseTerminal);
    }

    fn group_menu(&mut self, ui: &mut Ui, id: &str) {
        let Some(g) = self.doc.current().group(id).cloned() else { return };
        if Entry::new("Fit group").show(ui).clicked() {
            self.fit_group(id);
        }
        if Entry::new(if g.collapsed { "Expand" } else { "Collapse" }).show(ui).clicked() {
            self.toggle_group(id);
        }
        if Entry::new("New terminal in this group").show(ui).clicked() {
            self.open_new(Some(id.to_owned()));
        }
        let members = self.doc.current().members(id).map(|s| s.id.clone());
        let idle: Vec<_> = members.filter(|i| !self.has_program(i)).collect();
        let none = idle.is_empty().then_some("None of its terminals is stopped");
        if Entry::new("Start its stopped terminals").blocked(none).show(ui).clicked() {
            self.start_several(idle);
        }
        ui.separator();
        if Entry::new("Rename").show(ui).clicked() {
            self.dialog = Some(Dialog::rename_group(&g));
        }
        submenu(ui, "Accent", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (i, c) in theme::ACCENTS.iter().enumerate() {
                    let name = format!("Accent {}", i + 1);
                    if swatch(ui, *c, g.accent == Some(i as u8), &name).clicked()
                        && let Some(g) = self.doc.current_mut().group_mut(id)
                    {
                        g.accent = Some(i as u8);
                        self.touch();
                    }
                }
            });
            if Entry::new("No accent").show(ui).clicked()
                && let Some(g) = self.doc.current_mut().group_mut(id)
            {
                g.accent = None;
                self.touch();
            }
        });
        if Entry::new("Set project folder").show(ui).clicked() {
            self.dialog = Some(Dialog::GroupFolder(id.to_owned()));
            self.pick_folder();
        }
        if Entry::new("Duplicate configuration").show(ui).clicked() {
            self.duplicate_group(&g);
        }
        ui.separator();
        if Entry::new("Ungroup").show(ui).clicked() {
            self.edit_layout(|w| {
                for s in w.sessions.iter_mut().filter(|s| s.group.as_deref() == Some(id)) {
                    s.group = None;
                }
                w.groups.retain(|g| g.id != id);
            });
            self.selected_group = None;
        }
        if Entry::new("Close its terminals").show(ui).clicked() {
            let ids = self.doc.current().members(id).map(|s| s.id.clone()).collect();
            self.request_close(ids);
        }
    }
}
