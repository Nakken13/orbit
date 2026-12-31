//! Fixed tools at the top right, and the bar at the bottom: a new terminal and what is selected.

use eframe::egui::{Align2, Context, RichText, Ui, vec2};

use super::{area, compact, divider, strip};
use crate::app::App;
use crate::app::canvas::Menu;
use crate::app::controls::{icon_button, icon_label_button, menu};
use crate::geometry::Arrange;
use crate::icons::Icon;
use crate::settings::Action;
use crate::theme::{self, bar, space};

impl App {
    pub(super) fn top_right(&mut self, ctx: &Context) {
        let opacity = self.opacity(ctx, "tools");
        strip(ctx, "tools", Align2::RIGHT_TOP, vec2(-bar::EDGE, bar::EDGE), opacity, |ui| {
            // The history of events goes between them (`e12-timeline-panel`).
            for (icon, action) in [(Icon::Search, Action::Palette), (Icon::Settings, Action::Settings)] {
                if icon_button(ui, icon, &self.tip(action)).clicked() {
                    self.actions.push(action);
                }
            }
        });
    }

    pub(super) fn toolbar(&mut self, ctx: &Context) {
        let group = self.selected_group.clone().filter(|g| self.doc.current().group(g).is_some());
        let n = self.selection.len();
        let selected = n > 0 || group.is_some();
        if !selected && self.doc.current().is_empty() {
            // The middle of the window offers it.
            return;
        }
        // In the middle, unless the panel in the corner needs the place.
        let middle = ctx.content_rect().center().x;
        let half = area(ctx, "toolbar", Align2::CENTER_BOTTOM).map_or(0.0, |r| r.width() / 2.0);
        let most = area(ctx, "minimap", Align2::RIGHT_BOTTOM).map_or(middle, |r| r.left() - space::S - half);
        let at = vec2((most - middle).min(0.0), -bar::EDGE);
        // Icons only, and what the menu also has is left to it.
        let small = compact(ctx);
        let opacity = self.opacity(ctx, "toolbar");
        strip(ctx, "toolbar", Align2::CENTER_BOTTOM, at, opacity, |ui| {
            let label = if selected { "New" } else { "New terminal" };
            let tip = self.tip(Action::NewTerminal);
            let new = if selected && small {
                icon_button(ui, Icon::Plus, &tip)
            } else {
                icon_label_button(ui, Icon::Plus, theme::TEXT, label, &tip)
            };
            if new.clicked() {
                self.actions.push(Action::NewTerminal);
            }
            if !selected {
                return;
            }
            divider(ui);
            if let Some(g) = group {
                self.group_tools(ui, &g);
                return;
            }
            let ids = self.selection.clone();
            let w = self.doc.current();
            let terminals = ids.iter().filter(|id| w.session(id).is_some()).count();
            if n > 1 {
                ui.add_space(space::S);
                let count = if small { n.to_string() } else { format!("{n} selected") };
                ui.label(RichText::new(count).color(theme::SECONDARY));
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
            } else if terminals == 1 && icon_button(ui, Icon::Fit, &self.tip(Action::FocusTerminal)).clicked()
            {
                self.focus_session(&ids[0]);
            }
            if icon_button(ui, Icon::Group, &self.tip(Action::Group)).clicked() {
                self.group_selection();
            }
            // More has it too, but there is no More for several.
            let duplicate = !small || n > 1;
            if duplicate && icon_button(ui, Icon::Copy, &self.tip(Action::Duplicate)).clicked() {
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
            let tip = self.tip(Action::CloseTerminal);
            let close = if n > 1 {
                icon_label_button(ui, Icon::Close, theme::SECONDARY, &n.to_string(), &tip)
            } else {
                icon_button(ui, Icon::Close, &tip)
            };
            if close.clicked() {
                self.request_close(ids);
            }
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
