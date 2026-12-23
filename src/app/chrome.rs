//! Floating interface: workspace selector, attention bar, queue, toolbar, minimap and menus.

use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, Area, Context, Id, Layout, Order, Popup, Rect, RichText, Sense, Stroke, StrokeKind,
    Ui, Vec2, pos2, vec2,
};

use super::canvas::Menu;
use super::dialogs::Dialog;
use super::status::{Attention, Kind as StatusKind, elapsed};
use super::widgets::{hint, icon_button, icon_label_button, icon_toggle, panel, text};
use super::{App, Notice, Start};
use crate::geometry::{self as geo, Arrange, Camera, bounds, point};
use crate::icons::{self, Icon};
use crate::model::{Group, Kind, Workspace};
use crate::platform::load::Monitor;
use crate::settings::Action;
use crate::theme;

const EDGE: f32 = 14.0;

fn floating(id: &str, align: Align2, offset: Vec2) -> Area {
    Area::new(Id::unique(id)).anchor(align, offset).order(Order::Middle).fade_in(false)
}

impl App {
    pub(super) fn draw_chrome(&mut self, ctx: &Context) {
        let queue = self.queue();
        self.offscreen_marks(ctx, &queue);
        self.identity(ctx);
        self.attention_bar(ctx, &queue);
        self.top_right(ctx);
        self.navigation(ctx);
        if self.settings.show_minimap && !self.doc.current().sessions.is_empty() {
            self.minimap(ctx);
        }
        // The selection toolbar needs the room in a narrow window.
        let crowded = self.view.w < 780.0 && (!self.selection.is_empty() || self.selected_group.is_some());
        if self.settings.show_load && !crowded {
            self.load_bar(ctx);
        }
        self.toolbar(ctx);
        if self.queue_open {
            self.queue_panel(ctx, &queue);
        }
        if self.doc.current().sessions.is_empty() && self.dialog.is_none() {
            self.empty_state(ctx);
        }
        self.notice_bar(ctx);
    }

    fn tip(&self, a: Action) -> String {
        match self.settings.shortcut(a) {
            Some(s) => format!("{} ({s})", a.label()),
            None => a.label().to_owned(),
        }
    }

    fn identity(&mut self, ctx: &Context) {
        floating("identity", Align2::LEFT_TOP, vec2(EDGE, EDGE)).show(ctx, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let name = self.doc.current().name.clone();
                    let r = icon_label_button(ui, Icon::Orbit, theme::TEXT, &name, "Switch workspace");
                    Popup::menu(&r).show(|ui| self.workspace_menu(ui));
                });
            });
        });
    }

    fn workspace_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(220.0);
        let queue = self.queue();
        for i in 0..self.doc.workspaces.len() {
            let w = &self.doc.workspaces[i];
            let alerts = queue.iter().filter(|a| a.workspace == i && a.status.alerting()).count();
            let mut label = format!("{}   {}", w.name, w.sessions.len());
            if alerts > 0 {
                label.push_str(&format!("   {alerts} waiting"));
            }
            if ui.selectable_label(i == self.doc.active, label).clicked() {
                self.switch_workspace(i);
            }
        }
        ui.separator();
        if ui.button("New workspace").clicked() {
            self.dialog = Some(Dialog::name("New workspace", "", super::dialogs::Naming::NewWorkspace));
        }
        let (id, name) = (self.doc.current().id.clone(), self.doc.current().name.clone());
        if ui.button("Rename workspace").clicked() {
            self.dialog =
                Some(Dialog::name("Rename workspace", &name, super::dialogs::Naming::Workspace(id)));
        }
        if ui.button("Save as template").clicked() {
            self.dialog = Some(Dialog::name("Save as template", &name, super::dialogs::Naming::Template));
        }
        if !self.doc.templates.is_empty() {
            ui.menu_button("New from template", |ui| {
                for i in 0..self.doc.templates.len() {
                    if ui.button(self.doc.templates[i].name.clone()).clicked() {
                        self.open_template(i);
                    }
                }
            });
            ui.menu_button("Delete template", |ui| {
                for i in 0..self.doc.templates.len() {
                    if ui.button(self.doc.templates[i].name.clone()).clicked() {
                        self.doc.templates.remove(i);
                        self.touch();
                        break;
                    }
                }
            });
        }
        if self.doc.workspaces.len() > 1 && ui.button("Delete workspace").clicked() {
            self.dialog = Some(Dialog::DeleteWorkspace);
        }
    }

    pub(super) fn open_template(&mut self, i: usize) {
        self.doc.workspaces.push(self.doc.templates[i].instantiate());
        self.switch_workspace(self.doc.workspaces.len() - 1);
        self.fit_all();
        self.info("Terminals from a template start when you click them");
    }

    fn attention_bar(&mut self, ctx: &Context, queue: &[Attention]) {
        let total: usize = self.doc.workspaces.iter().map(|w| w.sessions.len()).sum();
        if total == 0 {
            return;
        }
        let working: Vec<String> = self
            .doc
            .workspaces
            .iter()
            .flat_map(|w| &w.sessions)
            .filter(|s| self.live.contains_key(&s.id) && self.status(s).kind == StatusKind::Working)
            .map(|s| s.id.clone())
            .collect();
        let of = |kinds: &[StatusKind]| -> Vec<String> {
            queue.iter().filter(|a| kinds.contains(&a.status.kind)).map(|a| a.id.clone()).collect()
        };
        let counts = [
            (StatusKind::Working, "working", working),
            (StatusKind::Error, "blocked", of(&[StatusKind::Error])),
            (StatusKind::Permission, "need permission", of(&[StatusKind::Permission])),
            (StatusKind::Question, "waiting for you", of(&[StatusKind::Question, StatusKind::Limited])),
            (StatusKind::Finished, "finished", of(&[StatusKind::Finished])),
        ];
        let narrow = self.view.w < 1100.0;
        floating("attention", Align2::CENTER_TOP, vec2(0.0, EDGE)).show(ctx, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let label = if narrow {
                        total.to_string()
                    } else {
                        format!("{total} terminal{}", if total == 1 { "" } else { "s" })
                    };
                    if icon_label_button(ui, Icon::Shell, theme::SECONDARY, &label, "Search sessions")
                        .clicked()
                    {
                        self.actions.push(Action::SearchSessions);
                    }
                    for (kind, words, ids) in &counts {
                        if ids.is_empty() {
                            continue;
                        }
                        let label = if narrow {
                            ids.len().to_string()
                        } else {
                            format!("{} {}", ids.len(), short(*kind))
                        };
                        let tip = format!("{} {words}. Click to visit the next one", ids.len());
                        if icon_label_button(ui, kind.icon(), kind.color(), &label, &tip).clicked() {
                            let at = self.active.as_ref().and_then(|a| ids.iter().position(|i| i == a));
                            let next = at.map_or(0, |i| (i + 1) % ids.len());
                            self.focus_session(&ids[next].clone());
                        }
                    }
                    let tip = self.tip(Action::Queue);
                    if icon_toggle(ui, Icon::Bell, &tip, self.queue_open).clicked() {
                        self.queue_open = !self.queue_open;
                    }
                });
            });
        });
    }

    fn queue_panel(&mut self, ctx: &Context, queue: &[Attention]) {
        let now = self.now_ms();
        floating("queue", Align2::CENTER_TOP, vec2(0.0, EDGE + 46.0)).show(ctx, |ui| {
            panel().inner_margin(8).show(ui, |ui| {
                ui.set_width(460.0);
                if queue.is_empty() {
                    ui.add_space(6.0);
                    ui.vertical_centered(|ui| hint(ui, "No session needs your attention"));
                    ui.add_space(6.0);
                    return;
                }
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for a in queue {
                        self.queue_row(ui, a, now);
                    }
                });
            });
        });
    }

    fn queue_row(&mut self, ui: &mut Ui, a: &Attention, now: u64) {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
        let inside = ui.rect_contains_pointer(rect);
        if inside || r.has_focus() {
            ui.painter().rect_filled(rect, 6.0, theme::RAISED);
        }
        let quiet = !a.status.alerting();
        let color = if quiet { theme::alpha(a.status.kind.color(), 0.6) } else { a.status.kind.color() };
        let p = ui.painter().clone();
        icons::draw(
            &p,
            a.status.kind.icon(),
            Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(17.0)),
            color,
        );
        let x = rect.left() + 38.0;
        let end = rect.right() - if inside { 76.0 } else { 58.0 };
        let ink = if quiet { theme::SECONDARY } else { theme::TEXT };
        let used = text(&p, pos2(x, rect.top() + 15.0), &a.name, theme::semibold(13.0), ink, end - x);
        let place = match &a.project {
            Some(p) if a.workspace == self.doc.active => p.clone(),
            Some(p) => format!("{p} · {}", self.doc.workspaces[a.workspace].name),
            None => String::new(),
        };
        text(
            &p,
            pos2(x + used + 8.0, rect.top() + 15.0),
            &place,
            theme::ui_font(12.0),
            theme::MUTED,
            end - x - used - 8.0,
        );
        text(
            &p,
            pos2(x, rect.top() + 32.0),
            &a.status.describe(),
            theme::ui_font(12.0),
            theme::SECONDARY,
            end - x,
        );
        if inside {
            let mut ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink(8.0))
                    .layout(Layout::right_to_left(Align::Center)),
            );
            ui.spacing_mut().item_spacing.x = 2.0;
            if let Some(h) = self.hub.clone() {
                if icon_button(&mut ui, Icon::Clock, "Snooze for 10 minutes").clicked() {
                    h.snooze(&a.id, 600_000);
                }
                if icon_button(&mut ui, Icon::Check, "Acknowledge. The session keeps waiting").clicked() {
                    h.acknowledge(&a.id);
                }
            }
        } else if let Some(since) = a.status.since_ms {
            p.text(
                pos2(rect.right() - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                elapsed(now.saturating_sub(since)),
                theme::ui_font(12.0),
                color,
            );
        }
        r.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("{}: {}", a.name, a.status.describe()),
            )
        });
        if r.clicked() {
            self.queue_open = false;
            self.focus_session(&a.id);
        }
    }

    fn top_right(&mut self, ctx: &Context) {
        floating("tools", Align2::RIGHT_TOP, vec2(-EDGE, EDGE)).show(ctx, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if icon_button(ui, Icon::Search, &self.tip(Action::Palette)).clicked() {
                        self.actions.push(Action::Palette);
                    }
                    if icon_button(ui, Icon::Settings, &self.tip(Action::Settings)).clicked() {
                        self.actions.push(Action::Settings);
                    }
                    if icon_label_button(ui, Icon::Plus, theme::TEXT, "New", &self.tip(Action::NewTerminal))
                        .clicked()
                    {
                        self.actions.push(Action::NewTerminal);
                    }
                });
            });
        });
    }

    fn navigation(&mut self, ctx: &Context) {
        floating("navigation", Align2::LEFT_BOTTOM, vec2(EDGE, -EDGE)).show(ctx, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if icon_button(ui, Icon::Minus, &self.tip(Action::ZoomOut)).clicked() {
                        self.zoom_by(0.8);
                    }
                    let zoom = format!("{:.0}%", self.doc.current().camera.zoom * 100.0);
                    let r = ui.add_sized(
                        vec2(48.0, 28.0),
                        egui::Button::new(RichText::new(zoom).color(theme::SECONDARY)).frame(false),
                    );
                    if r.on_hover_text("Zoom to 100%").clicked() {
                        let z = 1.0 / self.doc.current().camera.zoom;
                        self.zoom_by(z);
                    }
                    if icon_button(ui, Icon::Plus, &self.tip(Action::ZoomIn)).clicked() {
                        self.zoom_by(1.25);
                    }
                    if icon_button(ui, Icon::Fit, &self.tip(Action::FitAll)).clicked() {
                        self.fit_all();
                    }
                    let here = self.doc.current().id.clone();
                    let can_go_back = self.back.iter().any(|b| b.0 == here);
                    ui.add_enabled_ui(can_go_back, |ui| {
                        if icon_button(ui, Icon::Back, &self.tip(Action::Back)).clicked() {
                            self.go_back();
                        }
                    });
                });
            });
        });
    }

    fn toolbar(&mut self, ctx: &Context) {
        let group = self.selected_group.clone().filter(|g| self.doc.current().group(g).is_some());
        let n = self.selection.len();
        if n == 0 && group.is_none() {
            return;
        }
        floating("toolbar", Align2::CENTER_BOTTOM, vec2(0.0, -EDGE)).show(ctx, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if let Some(g) = group {
                        self.group_tools(ui, &g);
                        return;
                    }
                    let ids = self.selection.clone();
                    if n > 1 {
                        ui.add_space(8.0);
                        ui.label(RichText::new(format!("{n} selected")).color(theme::SECONDARY));
                        ui.add_space(6.0);
                        if icon_button(ui, Icon::Grid, "Arrange in a grid").clicked() {
                            self.arrange(Arrange::Grid);
                        }
                        if icon_button(ui, Icon::Columns, "Arrange in a row").clicked() {
                            self.arrange(Arrange::Horizontal);
                        }
                        if icon_button(ui, Icon::Rows, "Arrange in a column").clicked() {
                            self.arrange(Arrange::Vertical);
                        }
                    } else if icon_button(ui, Icon::Fit, &self.tip(Action::FocusTerminal)).clicked() {
                        self.focus_session(&ids[0]);
                    }
                    if icon_button(ui, Icon::Group, &self.tip(Action::Group)).clicked() {
                        self.group_selection();
                    }
                    if icon_button(ui, Icon::Plus, &self.tip(Action::Duplicate)).clicked() {
                        self.duplicate(&ids);
                    }
                    if n == 1 {
                        if icon_button(ui, Icon::Folder, "Open folder").clicked() {
                            self.open_folder(&ids[0]);
                        }
                        let r = icon_button(ui, Icon::More, "More actions");
                        if r.clicked() {
                            self.canvas.menu = Menu::Session(ids[0].clone());
                        }
                        Popup::menu(&r).show(|ui| self.context_menu(ui));
                    }
                    if icon_button(ui, Icon::Close, &self.tip(Action::CloseTerminal)).clicked() {
                        self.request_close(ids);
                    }
                });
            });
        });
    }

    fn group_tools(&mut self, ui: &mut Ui, id: &str) {
        let collapsed = self.doc.current().group(id).is_some_and(|g| g.collapsed);
        if icon_button(ui, Icon::Fit, "Focus group").clicked() {
            self.focus_group(id);
        }
        let (icon, tip) = if collapsed {
            (Icon::ChevronRight, "Expand group")
        } else {
            (Icon::ChevronDown, "Collapse group")
        };
        if icon_button(ui, icon, tip).clicked() {
            self.toggle_group(id);
        }
        if icon_button(ui, Icon::Grid, "Arrange members").clicked() {
            self.arrange(Arrange::Balanced);
        }
        if icon_button(ui, Icon::Plus, "New terminal in this group").clicked() {
            self.open_new(Some(id.to_owned()));
        }
        let r = icon_button(ui, Icon::More, "More actions");
        if r.clicked() {
            self.canvas.menu = Menu::Group(id.to_owned());
        }
        Popup::menu(&r).show(|ui| self.context_menu(ui));
    }

    fn toggle_group(&mut self, id: &str) {
        self.edit_layout(|w| {
            if let Some(g) = w.group_mut(id) {
                g.collapsed = !g.collapsed;
            }
        });
        // A hidden terminal must not keep the keyboard.
        if let Some(a) = self.active.clone()
            && self.doc.current().session(&a).is_some_and(|s| self.doc.current().is_hidden(s))
        {
            self.active = None;
        }
    }

    fn open_folder(&mut self, id: &str) {
        let dir = self.doc.current().session(id).and_then(|s| s.cwd.clone());
        if !dir.is_some_and(|d| crate::platform::shell::open_directory(&d)) {
            self.error("This terminal has no folder to open");
        }
    }

    // ---- Context menus --------------------------------------------------------------------------

    pub(super) fn context_menu(&mut self, ui: &mut Ui) {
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
            b = b.shortcut_text(RichText::new(s.to_string()).color(theme::MUTED));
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
        let running = self.live.get(id).is_some_and(super::Live::running);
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
            self.dialog =
                Some(Dialog::name("Rename terminal", &s.name, super::dialogs::Naming::Session(id.into())));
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
        if running && ui.button(RichText::new("End all its processes").color(theme::APPROVAL)).clicked() {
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
            self.dialog =
                Some(Dialog::name("Rename group", &g.name, super::dialogs::Naming::Group(id.into())));
        }
        ui.menu_button("Accent", |ui| {
            ui.horizontal(|ui| {
                for (i, c) in theme::ACCENTS.iter().enumerate() {
                    let (rect, r) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                    ui.painter().circle_filled(rect.center(), 8.0, *c);
                    if g.accent == Some(i as u8) || r.hovered() {
                        ui.painter().circle_stroke(rect.center(), 10.0, Stroke::new(1.0, theme::TEXT));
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

    /// Copies members and layout next to the original. The copies are not started.
    fn duplicate_group(&mut self, g: &Group) {
        self.edit_layout(|w| {
            let area = w.content().unwrap_or(g.rect);
            let dx = area.right() + 2.0 * geo::GAP - g.rect.x;
            let mut copy = Group::new(format!("{} copy", g.name), g.rect);
            copy.rect = g.rect.translated(dx, 0.0);
            (copy.accent, copy.dir) = (g.accent, g.dir.clone());
            let members: Vec<_> = w.members(&g.id).map(crate::model::Session::duplicate).collect();
            for mut s in members {
                s.rect = s.rect.translated(dx, 0.0);
                s.group = Some(copy.id.clone());
                s.name = w.unique_name(&s.name);
                w.sessions.push(s);
            }
            w.groups.push(copy);
        });
        self.fit_all();
    }

    // ---- Computer load --------------------------------------------------------------------------

    fn load_bar(&mut self, ctx: &Context) {
        let monitor = self.load.get_or_insert_with(|| {
            let ctx = ctx.clone();
            Monitor::start(move || ctx.request_repaint())
        });
        let (load, next) = monitor.read();
        ctx.request_repaint_after(next);
        let gb = |bytes: u64| bytes as f64 / f64::from(1 << 30);
        let memory = format!("Memory in use: {:.1} of {:.1} GB", gb(load.memory_used), gb(load.memory_total));
        floating("load", Align2::RIGHT_BOTTOM, vec2(-EDGE, -EDGE)).show(ctx, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (name, value, tip) in [
                        ("CPU", load.cpu, "Processor load of this computer"),
                        ("RAM", load.memory, memory.as_str()),
                        ("GPU", load.gpu, "Graphics load of this computer"),
                    ] {
                        // Fixed width: the bar must not move when a number gains a digit.
                        let (rect, r) = ui.allocate_exact_size(vec2(72.0, 28.0), Sense::hover());
                        let value = value.map_or("–".to_owned(), |v| format!("{v}%"));
                        let (left, right) = (rect.left_center(), rect.right_center());
                        let p = ui.painter();
                        text(p, left + vec2(6.0, 0.0), name, theme::ui_font(12.0), theme::MUTED, 30.0);
                        p.text(
                            right - vec2(6.0, 0.0),
                            Align2::RIGHT_CENTER,
                            &value,
                            theme::ui_font(12.0),
                            theme::TEXT,
                        );
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{name} {value}"))
                        });
                        r.on_hover_text(tip);
                    }
                });
            });
        });
    }

    // ---- Minimap and off-screen marks -----------------------------------------------------------

    fn minimap(&mut self, ctx: &Context) {
        let size = vec2(188.0, 118.0);
        let above = if self.settings.show_load { 46.0 } else { 0.0 };
        floating("minimap", Align2::RIGHT_BOTTOM, vec2(-EDGE, -EDGE - above)).show(ctx, |ui| {
            panel().inner_margin(6).show(ui, |ui| {
                let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
                let w: &Workspace = self.doc.current();
                let visible = w.camera.visible(self.view.w, self.view.h);
                let Some(content) = w.content() else { return };
                let all = bounds([content, visible]).unwrap_or(content);
                let fitted =
                    Camera::fitting_free(all, geo::Rect::new(0.0, 0.0, size.x.into(), size.y.into()));
                // Moving the view changes what the map must show. Refitting it under a held pointer would
                // move the view again, faster and faster.
                let pointer = r.interact_pointer_pos();
                let pressed = pointer.is_some() && self.minimap_hold.is_none();
                let map = self.minimap_hold.unwrap_or(fitted);
                self.minimap_hold = pointer.map(|_| map);
                let place = |r: geo::Rect| {
                    let s = map.rect_to_screen(r);
                    Rect::from_min_size(
                        rect.min + vec2(s.x as f32, s.y as f32),
                        vec2((s.w as f32).max(3.0), (s.h as f32).max(3.0)),
                    )
                };
                let p = ui.painter_at(rect);
                for g in &w.groups {
                    p.rect_stroke(
                        place(g.shown()),
                        2.0,
                        Stroke::new(1.0, theme::BORDER_HOVER),
                        StrokeKind::Inside,
                    );
                }
                for s in w.sessions.iter().filter(|s| !w.is_hidden(s)) {
                    let status = self.status(s);
                    let m = place(s.rect);
                    let strong = status.needs_attention() || status.kind == StatusKind::Working;
                    p.rect_filled(
                        m,
                        1.5,
                        if strong {
                            theme::alpha(status.kind.color(), if status.alerting() { 1.0 } else { 0.45 })
                        } else {
                            theme::BORDER_HOVER
                        },
                    );
                }
                p.rect_stroke(
                    place(visible).intersect(rect),
                    2.0,
                    Stroke::new(1.0, theme::SECONDARY),
                    StrokeKind::Inside,
                );
                if let Some(at) = pointer {
                    let q = at - rect.min;
                    let c = map.to_world(point(q.x.into(), q.y.into()));
                    let z = w.camera.zoom;
                    let origin = point(c.x - self.view.w / 2.0 / z, c.y - self.view.h / 2.0 / z);
                    if pressed {
                        let ws = self.doc.current().id.clone();
                        let from = self.doc.current().camera;
                        self.back.push((ws, from));
                    }
                    self.flight = None;
                    self.doc.current_mut().camera.origin = origin;
                    self.touch();
                }
            });
        });
    }

    /// Chips at the window edge pointing to alerting terminals outside the view.
    fn offscreen_marks(&mut self, ctx: &Context, queue: &[Attention]) {
        let (camera, w) = (self.doc.current().camera, self.doc.current());
        let view = camera.visible(self.view.w, self.view.h);
        let frame =
            Rect::from_min_max(pos2(34.0, 82.0), pos2(self.view.w as f32 - 34.0, self.view.h as f32 - 82.0));
        if !frame.is_positive() {
            return;
        }
        // Nearby marks merge; the most urgent one names the chip.
        let mut chips: Vec<(egui::Pos2, f32, &Attention, usize)> = Vec::new();
        for a in queue.iter().filter(|a| a.workspace == self.doc.active && a.status.alerting()) {
            let Some(s) = w.session(&a.id) else { continue };
            let r = match s.group.as_deref().and_then(|g| w.group(g)).filter(|g| g.collapsed) {
                Some(g) => g.shown(),
                None => s.rect,
            };
            if r.intersects(&view) {
                continue;
            }
            let c = camera.to_screen(r.center());
            let mid = frame.center();
            let d = vec2(c.x as f32, c.y as f32) - mid.to_vec2();
            let k = (frame.width() / 2.0 / d.x.abs().max(0.01))
                .min(frame.height() / 2.0 / d.y.abs().max(0.01))
                .min(1.0);
            let at = mid + d * k;
            match chips.iter_mut().find(|c| c.0.distance(at) < 46.0) {
                Some(c) => c.3 += 1,
                None => chips.push((at, d.angle(), a, 1)),
            }
        }
        let mut go = None;
        for (i, (at, angle, a, n)) in chips.into_iter().enumerate() {
            Area::new(Id::unique(("offscreen", i)))
                .fixed_pos(at)
                .pivot(Align2::CENTER_CENTER)
                .order(Order::Middle)
                .fade_in(false)
                .show(ctx, |ui| {
                    let width = if n > 1 { 62.0 } else { 48.0 };
                    let (rect, r) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
                    let color = a.status.kind.color();
                    let p = ui.painter();
                    p.rect(
                        rect,
                        8.0,
                        if r.hovered() { theme::HOVER } else { theme::RAISED },
                        Stroke::new(1.5, color),
                        StrokeKind::Inside,
                    );
                    icons::draw(
                        p,
                        a.status.kind.icon(),
                        Rect::from_center_size(pos2(rect.left() + 15.0, rect.center().y), Vec2::splat(14.0)),
                        color,
                    );
                    if n > 1 {
                        p.text(
                            pos2(rect.left() + 31.0, rect.center().y),
                            Align2::CENTER_CENTER,
                            n,
                            theme::semibold(12.0),
                            theme::TEXT,
                        );
                    }
                    let c = pos2(rect.right() - 14.0, rect.center().y);
                    let dir = Vec2::angled(angle);
                    let side = dir.rot90();
                    let line = Stroke::new(1.6, color);
                    p.line_segment([c - dir * 6.0, c + dir * 5.0], line);
                    p.add(egui::Shape::line(
                        vec![c + dir + side * 4.0, c + dir * 5.0, c + dir - side * 4.0],
                        line,
                    ));
                    if r.on_hover_text(format!("{}: {}", a.name, a.status.describe())).clicked() {
                        go = Some(a.id.clone());
                    }
                });
        }
        if let Some(id) = go {
            self.focus_session(&id);
        }
    }

    // ---- States ---------------------------------------------------------------------------------

    fn empty_state(&mut self, ctx: &Context) {
        floating("empty", Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_width(420.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                icons::draw(ui.painter(), Icon::Orbit, r, theme::SECONDARY);
                ui.add_space(6.0);
                ui.label(RichText::new("Open your first terminal").font(theme::semibold(19.0)).color(theme::TEXT));
                ui.label(RichText::new("Place Claude Code sessions and shells side by side, then zoom out to see which ones need you.").color(theme::SECONDARY));
                ui.add_space(10.0);
                if super::widgets::primary(ui, true, "New terminal").clicked() {
                    self.actions.push(Action::NewTerminal);
                }
                if let Some(s) = self.settings.shortcut(Action::NewTerminal) {
                    hint(ui, s.to_string());
                }
                if matches!(self.cli, super::CliState::Missing) {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Claude Code was not found on this computer. Shells still work.").color(theme::WAITING));
                }
            });
        });
    }

    fn notice_bar(&mut self, ctx: &Context) {
        let Some((notice, since)) = self.notice.clone() else { return self.problem_bar(ctx) };
        let (icon, color, words, life) = match notice {
            Notice::Info(t) => (Icon::Check, theme::SECONDARY, t, 2.5),
            Notice::Error(t) => (Icon::Alert, theme::ERROR, t, 9.0),
        };
        let left = life - since.elapsed().as_secs_f32();
        if left <= 0.0 {
            self.notice = None;
            return self.problem_bar(ctx);
        }
        ctx.request_repaint_after(Duration::from_secs_f32(left + 0.01));
        floating("notice", Align2::CENTER_BOTTOM, vec2(0.0, -EDGE - 48.0)).show(ctx, |ui| {
            panel().show(ui, |ui| {
                ui.horizontal(|ui| {
                    if icon_label_button(ui, icon, color, &words, "Dismiss").clicked() {
                        self.notice = None;
                    }
                });
            });
        });
    }

    /// Oldest problem found while starting, in full: a reason given by Windows can be long.
    fn problem_bar(&mut self, ctx: &Context) {
        let Some(words) = self.problems.first() else { return };
        let dismissed = floating("problem", Align2::CENTER_BOTTOM, vec2(0.0, -EDGE - 48.0))
            .show(ctx, |ui| {
                let row = |ui: &mut Ui| {
                    let (icon, _) = ui.allocate_exact_size(vec2(24.0, 28.0), Sense::hover());
                    let icon = Rect::from_center_size(icon.center(), Vec2::splat(15.0));
                    icons::draw(ui.painter(), Icon::Alert, icon, theme::ERROR);
                    ui.scope(|ui| {
                        ui.set_max_width(480.0);
                        ui.add(egui::Label::new(egui::RichText::new(words).color(theme::TEXT)).wrap());
                    });
                    super::widgets::secondary(ui, "Dismiss").clicked()
                };
                panel().inner_margin(8).show(ui, |ui| ui.horizontal(row).inner).inner
            })
            .inner;
        if dismissed {
            self.problems.remove(0);
        }
    }
}

fn short(k: StatusKind) -> &'static str {
    match k {
        StatusKind::Working => "working",
        StatusKind::Error => "blocked",
        StatusKind::Permission => "permission",
        StatusKind::Question => "waiting",
        _ => "finished",
    }
}
