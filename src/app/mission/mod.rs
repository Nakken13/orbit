//! Mission Control: every session of every workspace in one list over the canvas. It only reads states
//! and moves the user; it never writes to a program.

mod intervention;
mod list;
mod panel;

use std::time::Duration;

use eframe::egui::{Context, Event, FocusDirection, Key, Modifiers, Popup};

use super::App;
use super::camera::WayBack;
use super::chrome::notices::Notice;
use super::controls::{is_enter, refocus};
use super::dialogs::{Dialog, Outcome};
use crate::settings::{Action, Shortcut};
use crate::terminal::render::{Geometry, Spec};
pub(super) use intervention::Intervention;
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
    peek: bool,
    /// What the peek shows, with all that it depends on: run and content of the terminal, glyphs and size.
    peeked: Option<((u64, u64, u64, Spec), Geometry)>,
    /// The pointer moved after the last arrow, so the details are about the row under it.
    pointed: bool,
    /// The row whose snooze menu was opened last.
    menu_of: Option<String>,
}

/// What the user asked for in this frame.
enum Act {
    /// To this session, or else to the chosen row, once what was typed in the same frame has filtered the list.
    Go(Option<String>),
    Inspect(String),
    Acknowledge(String),
    Snooze(String, Duration),
    Update,
    Close,
    /// Leaves the list for the next session that needs attention.
    Next,
    /// Leaves the list for the queue.
    Queue,
    /// Leaves the list to handle the requests one after another.
    Intervene,
}

/// Whether this combination may write a character, or move in a text. Function keys do neither.
fn writes(s: Shortcut) -> bool {
    !(s.modifiers.ctrl || s.modifiers.alt || (Key::F1..=Key::F35).contains(&s.key))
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

/// Whether Enter was pressed. Takes it, with all that was typed after it in the same frame.
fn enter(ctx: &Context) -> bool {
    ctx.input_mut(|i| {
        let at = i.events.iter().position(is_enter);
        if let Some(at) = at {
            let after = i.events.split_off(at);
            i.events.extend(after.into_iter().filter(|e| {
                !matches!(
                    e,
                    Event::Key { pressed: true, .. } | Event::Text(_) | Event::Paste(_) | Event::Ime(_)
                )
            }));
        }
        // A key that is held down since before the list was opened.
        i.consume_key(Modifiers::NONE, Key::Enter);
        at.is_some()
    })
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

    pub(super) fn open_mission(&mut self) {
        let mut m = Box::<Mission>::default();
        m.list.sort(&self.mission_entries());
        self.dialog = Some(Dialog::Mission(m));
    }

    pub(super) fn mission(&mut self, ctx: &Context, m: &mut Mission) -> Outcome {
        let all = self.mission_entries();
        m.list.retain(&all);
        let act = self.mission_keys(ctx, m);
        let act = self.mission_panel(ctx, m, &all).or(act);
        // A snooze outlives the state, so it would hide the next request of a session that asks for nothing.
        let asks = |id: &String| all.iter().any(|e| e.id == *id && e.status.needs_attention());
        let act = act.filter(|a| match a {
            Act::Acknowledge(id) | Act::Snooze(id, _) => asks(id),
            _ => true,
        });
        match act {
            None => return Outcome::Keep,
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
                let Some(id) = id.or_else(|| m.list.cursor.clone()) else { return Outcome::Keep };
                self.visit(&id, |app| app.focus_session(&id));
                return Outcome::Close;
            }
            Some(Act::Inspect(id)) => {
                self.visit(&id, |app| app.show_in_inspector(&id));
                return Outcome::Close;
            }
            // At once: what is typed next is for the terminal that this gives the keyboard to.
            Some(Act::Next) => {
                self.run(Action::NextAttention);
                return Outcome::Close;
            }
            Some(Act::Queue) => {
                self.queue_open = true;
                return Outcome::Close;
            }
            Some(Act::Intervene) => {
                self.dialog = None;
                self.intervene();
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
        // One that writes a character belongs to the filter.
        let shortcut = |a: Action| self.settings.shortcut(a).is_some_and(|s| !writes(s) && pressed(ctx, s));
        if shortcut(Action::MissionControl) {
            return Some(Act::Close);
        }
        if shortcut(Action::NextAttention) {
            return Some(Act::Next);
        }
        if shortcut(Action::Intervene) {
            return Some(Act::Intervene);
        }
        if shortcut(Action::Queue) {
            return Some(Act::Queue);
        }
        if pressed(ctx, UPDATE) {
            return Some(Act::Update);
        }
        if pressed(ctx, PEEK) {
            m.peek = !m.peek;
        }
        // What is typed after Enter must not change the choice.
        let go = (ctx.text_edit_focused() || ctx.memory(|i| i.focused()).is_none()) && enter(ctx);
        let arrow = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let (up, down) = (arrow(Key::ArrowUp), arrow(Key::ArrowDown));
        if up || down {
            m.list.step(down);
            m.list.moved = true;
            m.pointed = false;
            refocus(ctx);
            // egui has already read the arrow, and would go to another control after this frame.
            ctx.memory_mut(|i| i.move_focus(FocusDirection::None));
        }
        if go {
            return Some(Act::Go(None));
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
    pub(super) fn visit(&mut self, id: &str, go: impl FnOnce(&mut Self)) {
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

    fn show_in_inspector(&mut self, id: &str) {
        if self.uncover(id).is_none() {
            return;
        }
        if self.active.as_deref() != Some(id) {
            self.free_keyboard();
        }
        self.select_only(id);
        // The mode hides the panel.
        self.leave_focus_mode(false);
        if !self.settings.blocks.inspector.open {
            self.run(Action::Inspector);
            // The panel takes a part of the window, and the session must be in what is left.
            let ctx = self.ctx.clone();
            self.place_view(&ctx, ctx.content_rect());
        }
        self.reveal(id);
        self.ctx.request_repaint();
    }
}
