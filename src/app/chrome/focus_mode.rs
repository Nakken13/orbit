//! Distraction-free mode: one terminal, no bars, and one sign for what needs the user. Never saved.

use eframe::egui::{Align2, Context, Popup, vec2};

use super::{drawn, floating};
use crate::app::App;
use crate::app::controls::Button;
use crate::app::status::{Attention, Kind};
use crate::app::widgets::panel;
use crate::geometry::{self as geo, Camera};
use crate::model::Document;
use crate::theme::{bar, space};

const TOP: [&str; 5] = ["identity", "attention", "tools", "launch", "reopen"];
const BOTTOM: [&str; 2] = ["toolbar", "minimap"];

pub(in crate::app) struct FocusMode {
    /// Stays lit while no terminal is active.
    terminal: String,
    /// Each workspace that was visited, with its view from before.
    views: Vec<(String, Camera)>,
    /// What was open on the bars, set aside so that Escape goes to the program.
    filter: Option<Kind>,
    queue: bool,
    launch: bool,
    reopen: bool,
    /// Bars that the pointer has brought back.
    top: bool,
    bottom: bool,
}

impl FocusMode {
    /// Gives each visited workspace its view from before, except `keep`.
    pub(in crate::app) fn restore(&self, doc: &mut Document, keep: Option<&str>) {
        for (id, camera) in &self.views {
            let other = keep != Some(id.as_str());
            if let Some(w) = doc.workspaces.iter_mut().find(|w| w.id == *id && other) {
                w.camera = *camera;
            }
        }
    }
}

impl App {
    pub(in crate::app) fn toggle_focus_mode(&mut self) {
        if self.focus_mode.is_some() {
            self.leave_focus_mode(true);
            return;
        }
        let Some(id) = self.chosen_terminal() else {
            self.info("Select a terminal first");
            return;
        };
        self.focus_mode = Some(FocusMode {
            terminal: id.clone(),
            views: Vec::new(),
            filter: self.filter.take(),
            queue: std::mem::take(&mut self.queue_open),
            launch: std::mem::take(&mut self.launch.open),
            reopen: std::mem::take(&mut self.reopen.open),
            top: false,
            bottom: false,
        });
        // The inspector gives up its place now, and its keys: it is not drawn to do it.
        let window = self.ctx.content_rect();
        self.view = geo::Rect::new(0.0, 0.0, window.width().into(), window.height().into());
        self.inspector.keys = Default::default();
        if let Some(files) = &mut self.files {
            files.keys = Default::default();
        }
        self.keep_view();
        self.focus_session(&id);
    }

    /// Called on arrival in a workspace, before its camera moves. A view already kept is given back.
    pub(in crate::app) fn keep_view(&mut self) {
        let (id, camera) = (self.doc.current().id.clone(), self.heading());
        let Some(mode) = &mut self.focus_mode else { return };
        match mode.views.iter().find(|(w, _)| *w == id) {
            Some((_, before)) => self.doc.current_mut().camera = *before,
            None => mode.views.push((id, camera)),
        }
    }

    /// Bars and views are as they were. The view in sight flies back, unless the user asked for another.
    pub(in crate::app) fn leave_focus_mode(&mut self, fly_back: bool) {
        let Some(mode) = self.focus_mode.take() else { return };
        let here = self.doc.current().id.clone();
        mode.restore(&mut self.doc, Some(&here));
        if fly_back && let Some((_, camera)) = mode.views.iter().find(|(id, _)| *id == here) {
            self.fly_to(*camera);
        }
        self.filter = mode.filter;
        self.queue_open = mode.queue;
        self.launch.open = mode.launch;
        self.reopen.open = mode.reopen;
        self.touch();
    }

    /// The mode follows the terminal in use. It ends when the one it shows is closed, or left behind in
    /// another workspace.
    pub(in crate::app) fn follow_focus_mode(&mut self) {
        let Some(mode) = &mut self.focus_mode else { return };
        if let Some(id) = &self.active {
            mode.terminal.clone_from(id);
        }
        if self.doc.current().session(&mode.terminal).is_none() {
            let closed = self.doc.locate(&mode.terminal).is_none();
            self.leave_focus_mode(closed);
        }
    }

    /// Whether the mode puts a veil over this session or object.
    pub(in crate::app) fn outside_focus(&self, id: &str) -> bool {
        self.focus_mode.as_ref().is_some_and(|f| f.terminal != id)
    }

    /// Whether the bars at the top and at the bottom are drawn.
    pub(super) fn bars_wanted(&mut self, ctx: &Context) -> (bool, bool) {
        let open = self.queue_open || self.launch.open || self.reopen.open || self.filter.is_some();
        let Some(mode) = &mut self.focus_mode else { return (true, true) };
        let (pointer, held) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        let window = ctx.content_rect();
        let menu = Popup::is_any_open(ctx);
        let band = bar::EDGE + bar::HEIGHT + space::S;
        let over = |ids: &[&str]| {
            pointer.is_some_and(|p| ids.iter().any(|id| drawn(ctx, id).is_some_and(|r| r.contains(p))))
        };
        // From each edge. A selection dragged to it brings nothing back.
        let top = pointer.map(|p| p.y - window.top());
        let bottom = pointer.map(|p| window.bottom() - p.y);
        let near = |d: Option<f32>, most: f32| d.is_some_and(|d| d < most);
        mode.top = !held && near(top, bar::EDGE) || mode.top && (menu || near(top, band) || over(&TOP));
        mode.bottom =
            !held && near(bottom, bar::EDGE) || mode.bottom && (menu || near(bottom, band) || over(&BOTTOM));
        (mode.top || open, mode.bottom)
    }

    /// Stands for the attention bar: permissions, questions and errors of every workspace.
    pub(super) fn focus_sign(&mut self, ctx: &Context, queue: &[Attention]) {
        let mut strong = queue.iter().filter(|a| a.status.strong());
        let Some(first) = strong.next() else { return };
        let n = 1 + strong.count();
        let words = n.to_string();
        let tip = format!("{}: {}", first.name, first.status.describe());
        let (kind, id) = (first.status.kind, first.id.clone());
        let mut go = false;
        floating("focus-sign", Align2::CENTER_TOP, vec2(0.0, bar::EDGE)).show(ctx, |ui| {
            panel(ui.ctx()).inner_margin(space::XS / 2.0).show(ui, |ui| {
                go = Button::labeled(kind.icon(), kind.color(), &words, &tip).show(ui).clicked();
            });
        });
        if go {
            self.focus_session(&id);
        }
    }
}
