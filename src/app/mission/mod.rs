//! Mission Control: every session of every workspace in one list over the canvas. It only reads states
//! and moves the user; it never writes to a program.

mod list;
mod panel;

use std::time::Duration;

use eframe::egui::{Context, Event, FocusDirection, Key, Modifiers, Popup};

use super::App;
use super::camera::ViewToken;
use super::chrome::notices::Notice;
use super::controls::{refocus, was_enter};
use super::dialogs::Outcome;
use crate::settings::{Action, Shortcut};
use crate::terminal::render::MeshCache;
use list::{Entry, List};

const TEN_MINUTES: Duration = Duration::from_secs(600);
const HOUR: Duration = Duration::from_secs(3600);

const PEEK: Shortcut = ctrl(Key::P);
const ACKNOWLEDGE: Shortcut = ctrl(Key::K);
const SNOOZE: Shortcut = ctrl(Key::S);
const SNOOZE_LONG: Shortcut = ctrl(Key::H);
const INSPECT: Shortcut = ctrl(Key::O);
const UPDATE: Shortcut = Shortcut { modifiers: Modifiers::NONE, key: Key::F5 };

/// No terminal has the keyboard while the list is open, so these take nothing from a program.
const fn ctrl(key: Key) -> Shortcut {
    Shortcut { modifiers: Modifiers::CTRL, key }
}

#[derive(Default)]
pub struct Mission {
    list: List,
    /// Not yet put in order for the first time.
    opened: bool,
    peek: bool,
    /// The terminal that is drawn in the peek, and which of its starts.
    peeked: Option<(String, u64)>,
    mesh: MeshCache,
    /// The row whose snooze menu was opened last.
    menu_of: Option<String>,
}

/// Where a session of another workspace was opened from.
pub(super) struct WayBack {
    from: ViewToken,
    to: ViewToken,
}

/// What the user asked for in this frame.
enum Act {
    Go(String),
    /// To the chosen row, once what was typed in the same frame has filtered the list.
    GoToChosen,
    Inspect(String),
    Acknowledge(String),
    Snooze(String, Duration),
    Update,
    Close,
    /// Leaves the list and does this instead.
    Run(Action),
}

/// Whether this combination was pressed, and nothing more: Ctrl+Alt is AltGr. Takes it from the text field.
fn pressed(ctx: &Context, s: Shortcut) -> bool {
    let mut first = false;
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            Event::Key { key, pressed: true, repeat, modifiers, .. } if s.matches(*key, *modifiers) => {
                first |= !repeat;
                false
            }
            _ => true,
        });
    });
    first
}

impl App {
    /// Every session of every workspace, as it is now.
    fn mission_entries(&self) -> Vec<Entry> {
        let sessions = self.doc.workspaces.iter().flat_map(|w| w.sessions.iter().map(move |s| (w, s)));
        let entry = |(w, s): (&crate::model::Workspace, &crate::model::Session)| {
            let view =
                self.hub.as_ref().filter(|_| self.live.contains_key(&s.id)).and_then(|h| h.view(&s.id));
            Entry {
                id: s.id.clone(),
                name: s.name.clone(),
                project: s.project(),
                workspace: w.name.clone(),
                status: self.status(s),
                last: view.and_then(|v| v.snapshot.detail.last),
            }
        };
        sessions.map(entry).collect()
    }

    pub(super) fn mission(&mut self, ctx: &Context, m: &mut Mission) -> Outcome {
        let all = self.mission_entries();
        if !std::mem::replace(&mut m.opened, true) {
            m.list.sort(&all);
        }
        m.list.retain(&all);
        let act = self.mission_keys(ctx, m);
        let act = match self.mission_panel(ctx, m, &all).or(act) {
            Some(Act::GoToChosen) => m.list.cursor.clone().map(Act::Go),
            act => act,
        };
        match act {
            None | Some(Act::GoToChosen) => return Outcome::Keep,
            Some(Act::Update) => m.list.sort(&all),
            Some(Act::Acknowledge(id)) => {
                if let Some(h) = &self.hub {
                    h.acknowledge(&id);
                }
            }
            Some(Act::Snooze(id, time)) => {
                if let Some(h) = &self.hub {
                    h.snooze(&id, time.as_millis() as u64);
                }
            }
            Some(Act::Go(id)) => {
                self.visit(&id, |app| app.focus_session(&id));
                return Outcome::Close;
            }
            Some(Act::Inspect(id)) => {
                self.visit(&id, |app| app.show_in_inspector(&id));
                return Outcome::Close;
            }
            Some(Act::Run(action)) => {
                self.actions.push(action);
                return Outcome::Close;
            }
            Some(Act::Close) => return Outcome::Close,
        }
        ctx.request_repaint();
        Outcome::Keep
    }

    /// Keys of the list. A menu that is open has its own.
    fn mission_keys(&self, ctx: &Context, m: &mut Mission) -> Option<Act> {
        if Popup::is_any_open(ctx) {
            return None;
        }
        // What the user types goes to the filter, unless Tab went to another control.
        if ctx.memory(|i| i.focused()).is_none() {
            refocus(ctx);
        }
        let shortcut = |a: Action| self.settings.shortcut(a).is_some_and(|s| pressed(ctx, s));
        if shortcut(Action::MissionControl) {
            return Some(Act::Close);
        }
        if let Some(a) = [Action::NextAttention, Action::Queue].into_iter().find(|a| shortcut(*a)) {
            return Some(Act::Run(a));
        }
        if pressed(ctx, UPDATE) {
            return Some(Act::Update);
        }
        if pressed(ctx, PEEK) {
            m.peek = !m.peek;
        }
        let arrow = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let (up, down) = (arrow(Key::ArrowUp), arrow(Key::ArrowDown));
        if up || down {
            m.list.step(down);
            m.list.moved = true;
            refocus(ctx);
            // egui has already read the arrow, and would go to another control after this frame.
            ctx.memory_mut(|i| i.move_focus(FocusDirection::None));
        }
        let free = ctx.text_edit_focused() || ctx.memory(|i| i.focused()).is_none();
        let go = free
            && ctx.input_mut(|i| {
                let new = was_enter(i);
                i.consume_key(Modifiers::NONE, Key::Enter);
                new
            });
        if go {
            return Some(Act::GoToChosen);
        }
        let id = m.list.cursor.clone()?;
        if pressed(ctx, INSPECT) {
            Some(Act::Inspect(id))
        } else if pressed(ctx, ACKNOWLEDGE) {
            Some(Act::Acknowledge(id))
        } else if pressed(ctx, SNOOZE) {
            Some(Act::Snooze(id, TEN_MINUTES))
        } else if pressed(ctx, SNOOZE_LONG) {
            Some(Act::Snooze(id, HOUR))
        } else {
            None
        }
    }

    /// Goes to a session. One in another workspace keeps a way back, because the history of views belongs to
    /// each workspace.
    fn visit(&mut self, id: &str, go: impl FnOnce(&mut Self)) {
        let Some((ws, _)) = self.doc.locate(id) else { return };
        let (from, other) = (self.view_token(), ws != self.doc.active);
        go(self);
        if other {
            let back = from.clone();
            let words = format!("Now in {}", self.doc.current().name);
            self.notify(Notice::info(words).offer("Go back", move |app| app.return_to(&back)));
            self.way_back = Some(WayBack { from, to: self.view_token() });
        }
    }

    /// Undoes the last visit to another workspace, when the camera is where that visit began.
    pub(super) fn leave_visit(&mut self) -> bool {
        let here = self.view_token();
        let Some(way) = self.way_back.take_if(|w| w.to == here) else { return false };
        self.return_to(&way.from);
        // It does nothing when that workspace no longer exists.
        self.view_token() != here
    }

    fn show_in_inspector(&mut self, id: &str) {
        let Some((ws, _)) = self.doc.locate(id) else { return };
        self.switch_workspace(ws);
        if self.active.as_deref() != Some(id) {
            self.active = None;
        }
        self.select_only(id);
        self.reveal(id);
        if !self.settings.blocks.inspector.open {
            self.actions.push(Action::Inspector);
        }
        self.ctx.request_repaint();
    }
}
