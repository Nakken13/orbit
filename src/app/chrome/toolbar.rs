//! Fixed tools at the top right, and the bar at the bottom: what can be made, or done with the selection.

use eframe::egui::{Align2, Context, Id, Rect, Response, RichText, Ui, Vec2, vec2};

use super::{area, compact, divider, strip};
use crate::app::canvas::{Menu, Tool};
use crate::app::controls::{Button, icon_button, icon_label_button, menu};
use crate::app::objects::OFFERS;
use crate::app::{App, CliState};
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
        let selected = !self.selection.is_empty() || group.is_some();
        // Only the main action keeps its word.
        let small = compact(ctx);
        let top = || ctx.memory(|m| m.area_rect(Id::unique("toolbar"))).map(|r| r.top());
        let last = top();
        strip(ctx, "toolbar", Align2::CENTER_BOTTOM, self.toolbar_offset(ctx), 1.0, |ui| {
            // Whoever moves the view must see it, and how to stop.
            if !selected || self.canvas.tool == Tool::Pan {
                self.pointer_tools(ui);
                divider(ui);
            }
            if !selected {
                self.create_tools(ui, small);
                return;
            }
            let tip = self.tip(Action::NewTerminal);
            if button(ui, Icon::Plus, (!small).then_some("New"), &tip).clicked() {
                self.actions.push(Action::NewTerminal);
            }
            divider(ui);
            match group {
                Some(g) => self.group_tools(ui, &g),
                None => self.selection_tools(ui, small),
            }
        });
        if top() != last {
            // The marks at the edge of the window are drawn before, and make room for it.
            ctx.request_repaint();
        }
    }

    /// In the middle of the bottom, unless the panel in the corner needs the place. Higher when the user
    /// types there: that line is never covered.
    fn toolbar_offset(&self, ctx: &Context) -> Vec2 {
        let middle = ctx.content_rect().center().x;
        let bar = area(ctx, "toolbar", Align2::CENTER_BOTTOM);
        let half = bar.map_or(0.0, |r| r.width() / 2.0);
        let left_of = |r: Rect| (r.left() - space::S - half - middle).min(0.0);
        let x = area(ctx, "minimap", Align2::RIGHT_BOTTOM).map_or(0.0, left_of);
        let line = bar.and_then(|r| self.typed_under(r.translate(vec2(x, 0.0))));
        let Some((line, bar)) = line.zip(bar) else { return vec2(x, -bar::EDGE) };
        // One place for every line that the bar would touch, so that it stays while the user types. The
        // inspector ends above the usual place, but not above this one.
        let up = bar.height() + line.height() + space::S;
        let x = area(ctx, "inspector", Align2::RIGHT_TOP).map_or(x, |r| left_of(r).min(x));
        vec2(x.max(bar::EDGE + half - middle), -bar::EDGE - up)
    }

    fn pointer_tools(&mut self, ui: &mut Ui) {
        for (icon, tool, action) in
            [(Icon::Pointer, Tool::Select, Action::Select), (Icon::Hand, Tool::Pan, Action::Pan)]
        {
            let on = self.canvas.tool == tool;
            if Button::icon(icon, &self.tip(action)).on(on).show(ui).clicked() {
                self.actions.push(action);
            }
        }
    }

    fn create_tools(&mut self, ui: &mut Ui, small: bool) {
        if button(ui, Icon::Shell, Some("Terminal"), &self.tip(Action::NewShell)).clicked() {
            self.actions.push(Action::NewShell);
        }
        let claude = (Icon::Claude, "Claude", Action::NewClaude);
        let claude = (!matches!(self.cli, CliState::Missing)).then_some(claude);
        let objects = OFFERS.iter().filter_map(|o| o.bar.map(|(icon, action)| (icon, o.label, action)));
        for (icon, label, action) in claude.into_iter().chain(objects) {
            if button(ui, icon, (!small).then_some(label), &self.tip(action)).clicked() {
                self.actions.push(action);
            }
        }
        if OFFERS.iter().any(|o| o.bar.is_none()) {
            let r = icon_button(ui, Icon::More, "More to create");
            menu(&r, |ui| self.more_to_create(ui));
        }
    }

    /// The main action of what is selected, then what every kind can do.
    fn selection_tools(&mut self, ui: &mut Ui, small: bool) {
        let ids = self.selection.clone();
        let one = if let [id] = ids.as_slice() { Some(id.clone()) } else { None };
        let folder = one.as_ref().and_then(|id| self.doc.current().session(id)).map(|s| s.cwd.is_some());
        match &one {
            None => {
                ui.add_space(space::S);
                let count = if small { ids.len().to_string() } else { format!("{} selected", ids.len()) };
                ui.label(RichText::new(count).color(theme::SECONDARY));
                ui.add_space(space::XS);
                let tip = self.tip(Action::Arrange);
                let r = Button::labeled(Icon::Grid, theme::TEXT, "Arrange", &tip).opens().show(ui);
                menu(&r, |ui| self.arrange_menu(ui));
            }
            Some(id) if folder.is_some() => {
                if button(ui, Icon::Fit, Some("Focus"), &self.tip(Action::FocusTerminal)).clicked() {
                    self.focus_session(id);
                }
            }
            Some(id) if self.can_edit(id) => {
                let tip = self.tip_as("Edit", Action::OpenSelected);
                if button(ui, Icon::Edit, Some("Edit"), &tip).clicked() {
                    self.begin_edit(id);
                }
            }
            Some(_) => {}
        }
        if icon_button(ui, Icon::Group, &self.tip(Action::Group)).clicked() {
            self.group_selection();
        }
        // More has it too, but there is no More for several.
        let duplicate = !small || one.is_none();
        if duplicate && icon_button(ui, Icon::Copy, &self.tip(Action::Duplicate)).clicked() {
            self.duplicate(&ids);
        }
        if let Some(id) = &one {
            if folder == Some(true) && icon_button(ui, Icon::Folder, "Open folder").clicked() {
                self.open_folder(id);
            }
            let r = icon_button(ui, Icon::More, "More actions");
            if r.clicked() {
                self.canvas.menu = self.menu_of(id.clone());
            }
            menu(&r, |ui| self.context_menu(ui));
        }
        let tip = self.tip(Action::CloseTerminal);
        let close = if one.is_none() {
            icon_label_button(ui, Icon::Close, theme::SECONDARY, &ids.len().to_string(), &tip)
        } else {
            icon_button(ui, Icon::Close, &tip)
        };
        if close.clicked() {
            self.request_close(ids);
        }
    }

    fn group_tools(&mut self, ui: &mut Ui, id: &str) {
        let collapsed = self.doc.current().group(id).is_some_and(|g| g.collapsed);
        let tip = self.tip_as("Fit group", Action::FitSelection);
        if button(ui, Icon::Fit, Some("Fit"), &tip).clicked() {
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
        if icon_button(ui, Icon::Grid, &self.tip_as("Arrange members", Action::Arrange)).clicked() {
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

/// With a word when there is room for one.
fn button(ui: &mut Ui, icon: Icon, label: Option<&str>, tip: &str) -> Response {
    match label {
        Some(label) => icon_label_button(ui, icon, theme::TEXT, label, tip),
        None => icon_button(ui, icon, tip),
    }
}
