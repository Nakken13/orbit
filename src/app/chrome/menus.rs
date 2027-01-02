//! Context menus of the canvas, terminals, objects and groups.

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::TermMode;
use eframe::egui::Ui;

use crate::app::canvas::Menu;
use crate::app::controls::{Entry, accents, submenu};
use crate::app::dialogs::Dialog;
use crate::app::edit::arrange::Scope;
use crate::app::objects::{OFFERS, Offer};
use crate::app::{App, CLAUDE_MISSING, CliState, Live, NO_CLAUDE, Start};
use crate::geometry as geo;
use crate::model::Kind;
use crate::settings::Action;

impl App {
    pub(in crate::app) fn context_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(200.0);
        match self.canvas.menu.clone() {
            Menu::Canvas => self.canvas_menu(ui),
            Menu::Session(id) => self.session_menu(ui, &id),
            Menu::Object(id) => self.object_menu(ui, &id),
            Menu::Group(id) => self.group_menu(ui, &id),
        }
    }

    fn item(&mut self, ui: &mut Ui, a: Action) {
        if self.chosen(ui, a) {
            self.actions.push(a);
        }
    }

    /// Entry of an action, for a menu that already says what the action is for.
    fn chosen(&self, ui: &mut Ui, a: Action) -> bool {
        let shortcut = self.settings.shortcut(a).map(|s| s.to_string());
        Entry::new(self.label(a)).shortcut(shortcut).show(ui).clicked()
    }

    /// What can be made at a place. The first entry has the keyboard when the menu `opens`.
    pub(in crate::app) fn create_menu(&mut self, ui: &mut Ui, at: geo::Point, opens: bool) {
        ui.set_min_width(140.0);
        let terminal = Entry::new("Terminal").show(ui);
        if opens {
            terminal.request_focus();
        }
        if terminal.clicked() {
            self.new_shell(at);
        }
        let missing = matches!(self.cli, CliState::Missing).then_some(CLAUDE_MISSING);
        if Entry::new("Claude").blocked(missing).show(ui).clicked() {
            self.new_claude(at);
        }
        self.offers(ui, at, |_| true);
    }

    fn offers(&mut self, ui: &mut Ui, at: geo::Point, which: fn(&Offer) -> bool) {
        for offer in OFFERS.iter().filter(|o| which(o)) {
            if Entry::new(offer.label).show(ui).clicked() {
                (offer.make)(self, at);
            }
        }
    }

    pub(in crate::app) fn new_shell(&mut self, at: geo::Point) {
        let kind = Some(self.settings.default_kind.clone()).filter(|k| !k.is_claude());
        self.open_new_at(at, kind.unwrap_or(Kind::PowerShell));
    }

    pub(in crate::app) fn new_claude(&mut self, at: geo::Point) {
        if matches!(self.cli, CliState::Missing) {
            self.info(NO_CLAUDE);
        } else {
            self.open_new_at(at, Kind::Claude);
        }
    }

    /// What can be made and has no place of its own in the toolbar.
    pub(super) fn more_to_create(&mut self, ui: &mut Ui) {
        ui.set_min_width(140.0);
        self.offers(ui, self.view_middle(), |o| o.bar.is_none());
    }

    pub(super) fn arrange_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(140.0);
        self.arrange_entries(ui, &Scope::Items(self.selection.clone()));
    }

    fn canvas_menu(&mut self, ui: &mut Ui) {
        self.item(ui, Action::NewTerminal);
        self.item(ui, Action::Compose);
        if self.chosen(ui, Action::NewNote) {
            self.create_note(self.canvas.clicked);
        }
        // Not the action, which would paste into a terminal that is still active.
        if self.chosen(ui, Action::Paste) {
            self.paste_objects();
        }
        self.item(ui, Action::FitAll);
        self.item(ui, Action::FitSelection);
        submenu(ui, "Arrange all", |ui| self.arrange_entries(ui, &Scope::All));
        ui.separator();
        self.item(ui, Action::Undo);
        self.item(ui, Action::Redo);
        ui.separator();
        let last = self.last_closed();
        let none = last.is_none().then_some("No terminal was closed since Orbit started");
        if Entry::new("Reopen closed terminal").blocked(none).show(ui).clicked()
            && let Some(id) = last
        {
            self.reopen(&[id]);
        }
        let ended = self.ended();
        let none = ended.is_empty().then_some("No program has ended in this workspace");
        if Entry::new("Close ended terminals").blocked(none).show(ui).clicked() {
            self.dialog = Some(Dialog::CloseEnded(ended));
        }
    }

    fn session_menu(&mut self, ui: &mut Ui, id: &str) {
        let Some(s) = self.doc.current().session(id).cloned() else { return };
        let running = self.live.get(id).is_some_and(Live::running);
        if running {
            // Its menu keeps the keyboard.
            self.make_active(id);
            // Also when it is too small to be typed in, where the actions are for the canvas.
            if self.chosen(ui, Action::Copy) {
                self.copy_text(id);
            }
            if self.chosen(ui, Action::Paste) {
                self.paste_into(id.to_owned());
            }
            if Entry::new("Select all").show(ui).clicked()
                && let Some(t) = self.terminal(id)
            {
                t.select_all();
            }
            self.item(ui, Action::FindInTerminal);
        }
        if let Some(t) = self.terminal(id) {
            let full = t.mode().contains(TermMode::ALT_SCREEN);
            let blocked = if full {
                Some("The program is using the full screen")
            } else {
                let empty = t.with(|t| t.grid().history_size()) == 0;
                empty.then_some("There is no history yet")
            };
            if Entry::new("Clear history").blocked(blocked).show(ui).clicked() {
                t.clear_history();
            }
            ui.separator();
        }
        self.item(ui, Action::FocusTerminal);
        self.item(ui, Action::Inspector);
        if self.chosen(ui, Action::Timeline) {
            self.open_timeline(Some(id));
        }
        if Entry::new("Rename").show(ui).clicked() {
            self.dialog = Some(Dialog::rename_session(&s));
        }
        self.item(ui, Action::Duplicate);
        if Entry::new("Duplicate with changes").show(ui).clicked() {
            self.open_new_like(&s);
        }
        if let Some(d) = s.cwd.clone() {
            if Entry::new("Files").show(ui).clicked() {
                self.open_files(id);
            }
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
        submenu(ui, "Layout", |ui| self.height_and_alignment(ui, id));
        self.arrange_submenu(ui);
        self.item(ui, Action::Group);
        ui.separator();
        if s.kind.is_claude() && !running {
            if s.conversation.is_some() && Entry::new("Resume conversation").show(ui).clicked() {
                self.start_several(vec![id.to_owned()]);
            }
            if Entry::new("Choose a conversation").show(ui).clicked() {
                self.start(id, Start::Pick);
            }
        }
        if !running && Entry::new("Start new").show(ui).clicked() {
            self.start(id, Start::Fresh);
        }
        if running {
            if Entry::new("Restart").show(ui).clicked() {
                self.dialog = Some(Dialog::Restart(id.to_owned()));
            }
            if Entry::new("End all its processes").danger().show(ui).clicked() {
                self.dialog = Some(Dialog::Kill(id.to_owned()));
            }
        }
        self.item(ui, Action::CloseTerminal);
    }

    fn object_menu(&mut self, ui: &mut Ui, id: &str) {
        if self.can_edit(id) && Entry::new("Edit").show(ui).clicked() {
            self.begin_edit(id);
        }
        self.note_menu(ui, id);
        self.document_menu(ui, id);
        self.snippet_menu(ui, id);
        self.link_menu(ui, id);
        self.item(ui, Action::Copy);
        self.item(ui, Action::Duplicate);
        self.item(ui, Action::Group);
        self.arrange_submenu(ui);
        ui.separator();
        self.height_and_alignment(ui, id);
        ui.separator();
        self.item(ui, Action::CloseTerminal);
    }

    fn arrange_submenu(&mut self, ui: &mut Ui) {
        if self.selection.len() > 1 {
            submenu(ui, "Arrange selection", |ui| self.arrange_menu(ui));
        }
    }

    fn height_and_alignment(&mut self, ui: &mut Ui, id: &str) {
        for (label, front) in [("Bring to front", true), ("Send to back", false)] {
            if Entry::new(label).show(ui).clicked() {
                self.restack(id, front);
            }
        }
        if self.selection.len() < 2 {
            return;
        }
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

    fn group_menu(&mut self, ui: &mut Ui, id: &str) {
        let w = self.doc.current();
        let Some(g) = w.group(id).cloned() else { return };
        let held = w.items().filter(|i| i.group() == Some(id)).count();
        let ids: Vec<String> = w.members(id).map(|s| s.id.clone()).collect();
        if Entry::new("Fit group").show(ui).clicked() {
            self.fit_group(id);
        }
        if !g.collapsed && held > 1 {
            let scope = Scope::Group(id.to_owned());
            submenu(ui, "Arrange members", |ui| self.arrange_entries(ui, &scope));
        }
        if Entry::new(if g.collapsed { "Expand" } else { "Collapse" }).show(ui).clicked() {
            self.toggle_group(id);
        }
        if Entry::new("New terminal in this group").show(ui).clicked() {
            self.open_new(Some(id.to_owned()));
        }
        let idle: Vec<_> = ids.iter().filter(|i| !self.has_program(i)).cloned().collect();
        let none = idle.is_empty().then_some("None of its terminals is stopped");
        if Entry::new("Start its stopped terminals").blocked(none).show(ui).clicked() {
            self.start_several(idle);
        }
        ui.separator();
        if Entry::new("Rename").show(ui).clicked() {
            self.dialog = Some(Dialog::rename_group(&g));
        }
        if !g.collapsed && Entry::new("Background").chosen(!g.clear).show(ui).clicked() {
            self.edit_layout(|w| w.group_mut(id).into_iter().for_each(|g| g.clear = !g.clear));
        }
        submenu(ui, "Accent", |ui| {
            if let Some(new) = accents(ui, g.accent, ["Accent", "No accent"])
                && let Some(g) = self.doc.current_mut().group_mut(id)
            {
                g.accent = new;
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
        if Entry::new(if held == 0 { "Remove group" } else { "Ungroup" }).show(ui).clicked() {
            self.ungroup(id);
        }
        if !ids.is_empty() && Entry::new("Close its terminals").show(ui).clicked() {
            self.request_close(ids);
        }
    }
}
