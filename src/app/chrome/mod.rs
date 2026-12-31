//! Floating interface around the canvas.

mod attention;
mod empty;
mod identity;
mod marks;
mod menus;
mod minimap;
pub(crate) mod monitor;
pub(in crate::app) mod notices;
mod toolbar;

use eframe::egui::{Align2, Area, Context, Id, Order, Vec2};

use super::App;
use crate::settings::Action;

pub(super) fn floating(id: &str, align: Align2, offset: Vec2) -> Area {
    Area::new(Id::unique(id)).anchor(align, offset).order(Order::Middle).fade_in(false)
}

impl App {
    pub(super) fn draw_chrome(&mut self, ctx: &Context) {
        let queue = self.queue();
        self.offscreen_marks(ctx, &queue);
        self.identity(ctx);
        self.launch_bar(ctx);
        self.attention_bar(ctx, &queue);
        self.top_right(ctx);
        self.navigation(ctx);
        if self.settings.show_minimap && !self.doc.current().is_empty() {
            self.minimap(ctx);
        }
        // The selection toolbar needs the room in a narrow window.
        let crowded = ctx.content_rect().width() < 780.0
            && (!self.selection.is_empty() || self.selected_group.is_some());
        if self.settings.blocks.load.show_load && !crowded {
            self.load_bar(ctx);
        }
        self.toolbar(ctx);
        self.inspector_panel(ctx);
        if self.queue_open {
            self.queue_panel(ctx, &queue);
        }
        if self.doc.current().is_empty() && self.dialog.is_none() {
            self.empty_state(ctx);
        }
        self.notice_bar(ctx);
    }

    pub(super) fn tip(&self, a: Action) -> String {
        let label = self.label(a);
        self.settings.shortcut(a).map_or_else(|| label.to_owned(), |s| format!("{label} ({s})"))
    }

    /// Name of an action, which depends on what is selected.
    pub(super) fn label(&self, a: Action) -> &'static str {
        let objects = || self.selection.iter().any(|id| self.doc.current().object(id).is_some());
        match a {
            Action::CloseTerminal if objects() => "Delete",
            Action::Duplicate if objects() => "Duplicate",
            a => a.label(),
        }
    }
}
