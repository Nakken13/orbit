//! Fixed tools, camera controls and the selection toolbar.

use eframe::egui::{Align2, Context, RichText, Ui, vec2};

use super::floating;
use crate::app::App;
use crate::app::camera::Way;
use crate::app::canvas::Menu;
use crate::app::controls::{Button, icon_button, icon_label_button, menu};
use crate::app::widgets::panel;
use crate::geometry::Arrange;
use crate::icons::Icon;
use crate::settings::Action;
use crate::theme::{self, bar, icon, space};

impl App {
    pub(super) fn top_right(&mut self, ctx: &Context) {
        floating("tools", Align2::RIGHT_TOP, vec2(-bar::EDGE, bar::EDGE)).show(ctx, |ui| {
            panel(ui.ctx()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::XS;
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

    pub(super) fn navigation(&mut self, ctx: &Context) {
        floating("navigation", Align2::LEFT_BOTTOM, vec2(bar::EDGE, -bar::EDGE)).show(ctx, |ui| {
            panel(ui.ctx()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::XS;
                    if icon_button(ui, Icon::Minus, &self.tip(Action::ZoomOut)).clicked() {
                        self.zoom_by(0.8);
                    }
                    let zoom = format!("{:.0}%", self.doc.current().camera.zoom * 100.0);
                    let real = Button::quiet(&zoom).at_least(vec2(48.0, icon::HIT)).tip("Zoom to 100%");
                    if real.show(ui).clicked() {
                        let z = 1.0 / self.doc.current().camera.zoom;
                        self.zoom_by(z);
                    }
                    if icon_button(ui, Icon::Plus, &self.tip(Action::ZoomIn)).clicked() {
                        self.zoom_by(1.25);
                    }
                    if icon_button(ui, Icon::Fit, &self.tip(Action::FitAll)).clicked() {
                        self.fit_all();
                    }
                    for (way, icon, action, none) in [
                        (Way::Back, Icon::Back, Action::Back, "There is no earlier view"),
                        (Way::Forward, Icon::Forward, Action::Forward, "There is no later view"),
                    ] {
                        let blocked = (!self.can_travel(way)).then_some(none);
                        if Button::icon(icon, &self.tip(action)).blocked(blocked).show(ui).clicked() {
                            self.travel(way);
                        }
                    }
                });
            });
        });
    }

    pub(super) fn toolbar(&mut self, ctx: &Context) {
        let group = self.selected_group.clone().filter(|g| self.doc.current().group(g).is_some());
        let n = self.selection.len();
        if n == 0 && group.is_none() {
            return;
        }
        floating("toolbar", Align2::CENTER_BOTTOM, vec2(0.0, -bar::EDGE)).show(ctx, |ui| {
            panel(ui.ctx()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::XS;
                    if let Some(g) = group {
                        self.group_tools(ui, &g);
                        return;
                    }
                    let ids = self.selection.clone();
                    let w = self.doc.current();
                    let terminals = ids.iter().filter(|id| w.session(id).is_some()).count();
                    if n > 1 {
                        ui.add_space(space::S);
                        ui.label(RichText::new(format!("{n} selected")).color(theme::SECONDARY));
                        ui.add_space(space::XS);
                        if icon_button(ui, Icon::Grid, "Arrange in a grid").clicked() {
                            self.arrange(Arrange::Grid);
                        }
                        if icon_button(ui, Icon::Columns, "Arrange in a row").clicked() {
                            self.arrange(Arrange::Horizontal);
                        }
                        if icon_button(ui, Icon::Rows, "Arrange in a column").clicked() {
                            self.arrange(Arrange::Vertical);
                        }
                    } else if terminals == 1
                        && icon_button(ui, Icon::Fit, &self.tip(Action::FocusTerminal)).clicked()
                    {
                        self.focus_session(&ids[0]);
                    }
                    if icon_button(ui, Icon::Group, &self.tip(Action::Group)).clicked() {
                        self.group_selection();
                    }
                    let names = if terminals == n {
                        ["Duplicate terminal", "Close terminal"]
                    } else {
                        ["Duplicate", "Delete"]
                    };
                    if icon_button(ui, Icon::Plus, &self.tip_as(names[0], Action::Duplicate)).clicked() {
                        self.duplicate(&ids);
                    }
                    if n == 1 {
                        if terminals == 1 && icon_button(ui, Icon::Folder, "Open folder").clicked() {
                            self.open_folder(&ids[0]);
                        }
                        let r = icon_button(ui, Icon::More, "More actions");
                        if r.clicked() {
                            self.canvas.menu = self.menu_of(ids[0].clone());
                        }
                        menu(&r, |ui| self.context_menu(ui));
                    }
                    if icon_button(ui, Icon::Close, &self.tip_as(names[1], Action::CloseTerminal)).clicked() {
                        self.request_close(ids);
                    }
                });
            });
        });
    }

    fn group_tools(&mut self, ui: &mut Ui, id: &str) {
        let collapsed = self.doc.current().group(id).is_some_and(|g| g.collapsed);
        if icon_button(ui, Icon::Fit, "Fit group").clicked() {
            self.fit_group(id);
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
        menu(&r, |ui| self.context_menu(ui));
    }
}
