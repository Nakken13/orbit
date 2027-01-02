//! Fixed tools at the top right, and the bar at the bottom: what can be made, or done with the selection.

use eframe::egui::{Align2, Context, Rect, Response, RichText, Ui, Vec2, vec2};

use super::{area, compact, divider, drawn, strip};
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
            let tools = [
                (Icon::Search, Action::Palette),
                (Icon::Clock, Action::Timeline),
                (Icon::Settings, Action::Settings),
            ];
            // A narrow window has no room for it beside the counts; the shortcut and the palette stay.
            let small = ctx.content_rect().width() < 800.0;
            for (icon, action) in tools.into_iter().filter(|t| !small || t.1 != Action::Timeline) {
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
        let top = || drawn(ctx, "toolbar").map(|r| r.top());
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
            self.action_button(ui, Icon::Plus, (!small).then_some("New"), Action::NewTerminal);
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
        self.action_button(ui, Icon::Shell, Some("Terminal"), Action::NewShell);
        let word = |label| (!small).then_some(label);
        if !matches!(self.cli, CliState::Missing) {
            self.action_button(ui, Icon::Claude, word("Claude"), Action::NewClaude);
        }
        for o in OFFERS {
            if let Some((icon, action)) = o.bar {
                self.action_button(ui, icon, word(o.label), action);
            }
        }
        if OFFERS.iter().any(|o| o.bar.is_none()) {
            let r = icon_button(ui, Icon::More, "More to create");
            menu(&r, |ui| self.more_to_create(ui));
        }
    }

    /// The main action of what is selected, then what every kind can do.
    fn selection_tools(&mut self, ui: &mut Ui, small: bool) {
        let count = self.selection.len();
        let one = self.selection.first().filter(|_| count == 1).cloned();
        let session = one.as_ref().and_then(|id| self.doc.current().session(id));
        let (terminal, folder) = (session.is_some(), session.is_some_and(|s| s.cwd.is_some()));
        match &one {
            None => {
                ui.add_space(space::S);
                let words = if small { count.to_string() } else { format!("{count} selected") };
                ui.label(RichText::new(words).color(theme::SECONDARY));
                ui.add_space(space::XS);
                let tip = self.tip(Action::Arrange);
                let r = Button::labeled(Icon::Grid, theme::TEXT, "Arrange", &tip).opens().show(ui);
                menu(&r, |ui| self.arrange_menu(ui));
            }
            Some(id) if terminal => {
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
        self.action_button(ui, Icon::Group, None, Action::Group);
        // More has it too, but there is no More for several.
        if !small || one.is_none() {
            self.action_button(ui, Icon::Copy, None, Action::Duplicate);
        }
        if let Some(id) = &one {
            if folder && icon_button(ui, Icon::Folder, "Open folder").clicked() {
                self.open_folder(id);
            }
            let r = icon_button(ui, Icon::More, "More actions");
            if r.clicked() {
                self.canvas.menu = self.menu_of(id.clone());
            }
            menu(&r, |ui| self.context_menu(ui));
            self.action_button(ui, Icon::Close, None, Action::CloseTerminal);
        } else {
            let tip = self.tip(Action::CloseTerminal);
            let close = icon_label_button(ui, Icon::Close, theme::SECONDARY, &count.to_string(), &tip);
            if close.clicked() {
                self.actions.push(Action::CloseTerminal);
            }
        }
    }

    /// Button of an action that has a shortcut or could have one.
    fn action_button(&mut self, ui: &mut Ui, icon: Icon, label: Option<&str>, action: Action) {
        if button(ui, icon, label, &self.tip(action)).clicked() {
            self.actions.push(action);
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
