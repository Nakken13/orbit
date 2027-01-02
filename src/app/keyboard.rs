//! Keyboard ownership. Exactly one terminal, one object or the interface receives each key.

use std::time::{Duration, Instant};

use alacritty_terminal::grid::Scroll;
use eframe::egui::{self, Event, ImeEvent, Key, Modifiers};

use super::App;
use super::canvas::Tool;
use super::status::Kind;
use crate::geometry::{Camera, Detail, detail};
use crate::settings::{Action, Owner};
use crate::terminal::input::{Peer, encode_key};

/// What the first press of a key went to. The key stays with it until it is released.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Taker {
    Terminal(String),
    /// The control inside an edited object.
    Object(String),
    Interface,
    /// Orbit itself. No one else sees the key.
    Shortcut,
}

/// A word that an input method composes.
pub(super) struct Word {
    /// Who had the keyboard then. A word typed ahead of the camera has no one yet, and is not kept here.
    begun: Taker,
    /// When the keyboard went to someone else.
    left: Option<Instant>,
}

/// Longest time that an input method takes to hand over a word that was cut short. It may also say
/// nothing, and what comes later is another word.
const LAST_WORD: Duration = Duration::from_secs(1);

/// Whether a panel has the keyboard, so that keys are neither for a terminal nor for the canvas.
#[derive(Default)]
pub(super) struct PanelKeys {
    /// It was pressed last, or a control in it has the ring.
    pub holds: bool,
    /// The terminal that had the keyboard before.
    pub took: Option<String>,
}

impl App {
    /// The terminal that owns the keyboard: active, readable, running, not covered by a dialog, and
    /// no control has the ring.
    pub(super) fn keyboard_target(&self, ctx: &egui::Context) -> Option<String> {
        let id = self.active.as_ref()?;
        let live = self.live.get(id)?;
        let free = self.dialog.is_none()
            && ctx.memory(|m| m.focused()).is_none()
            && !egui::Popup::is_any_open(ctx)
            && live.detail == Some(Detail::Interactive)
            && live.running();
        free.then(|| id.clone())
    }

    /// The object that owns the keyboard: edited in place, and not covered by a dialog.
    fn edited_object(&self) -> Option<String> {
        self.editing.as_ref().filter(|_| self.dialog.is_none()).map(|e| e.id.clone())
    }

    /// Whether what is copied and pasted is for the canvas: no terminal can be typed in, and no text is
    /// edited. An active terminal that is out of view or too small does not count.
    pub(super) fn canvas_has_keyboard(&self) -> bool {
        !self.expects_text()
            && self.editing.is_none()
            && self.dialog.is_none()
            && !self.panel_keys()
            && !self.ctx.text_edit_focused()
    }

    /// Whether this is an object. One that is taken hold of takes the keyboard from the terminal in use.
    pub(super) fn hold_object(&mut self, id: &str) -> bool {
        let object = self.doc.current().object(id).is_some();
        if object {
            self.active = None;
        }
        object
    }

    /// Takes the keyboard from any control, menu or object and gives it to this terminal, once it can be
    /// read.
    pub(super) fn give_keyboard(&mut self, id: &str) {
        self.end_edit();
        self.make_active(id);
        self.leave_controls();
    }

    /// The pointer is for the active terminal too, and no longer moves the view. Leaves an open menu alone.
    pub(super) fn make_active(&mut self, id: &str) {
        self.canvas.tool = Tool::Select;
        self.active = Some(id.to_owned());
    }

    /// An open menu would give the keyboard back to the terminal that it belongs to.
    fn leave_controls(&self) {
        if self.dialog.is_none() {
            egui::Popup::close_all(&self.ctx);
            self.ctx.memory_mut(|m| m.stop_text_input());
        }
    }

    /// Takes the keyboard from any terminal, object, control, menu or panel and leaves it to the canvas.
    pub(super) fn free_keyboard(&mut self) {
        self.end_edit();
        self.active = None;
        self.inspector.keys = PanelKeys::default();
        if let Some(files) = &mut self.files {
            files.keys = PanelKeys::default();
        }
        self.leave_controls();
    }

    /// Whether the inspector or the file tree has the keyboard.
    pub(super) fn panel_keys(&self) -> bool {
        self.inspector.keys.holds || self.files.as_ref().is_some_and(|f| f.keys.holds)
    }

    /// The terminal that had the keyboard before a panel that closes gets it again.
    pub(super) fn give_back(&mut self, keys: PanelKeys) {
        if let Some(id) = keys.took.filter(|_| keys.holds)
            && self.doc.current().session(&id).is_some()
        {
            self.give_keyboard(&id);
        }
    }

    /// A press in the panel takes the keyboard from the terminal, one elsewhere takes it from the panel.
    pub(super) fn follow_panel(&mut self, ctx: &egui::Context, panel: &egui::Response, keys: &mut PanelKeys) {
        if self.dialog.is_some() {
            return;
        }
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        let ring = ctx.memory(|m| m.focused());
        let has =
            |id| ctx.viewport(|v| v.this_pass.widgets.get(id).map(|w| w.layer_id)) == Some(panel.layer_id);
        // A menu of the panel lies beside it: what is chosen there is still chosen in the panel.
        let menu = |at| {
            egui::Popup::is_any_open(ctx)
                && ctx.layer_id_at(at).is_some_and(|l| l.order == egui::Order::Foreground)
        };
        if let Some(at) = pressed {
            if keys.holds && menu(at) {
                return;
            }
            let inside = panel.rect.contains(at) && ctx.layer_id_at(at) == Some(panel.layer_id);
            keys.holds = inside;
            // egui leaves the ring where it was until the button is released.
            if let Some(id) = ring.filter(|id| has(*id) != inside) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            if !inside {
                keys.took = None;
            } else if let Some(id) = self.active.take() {
                self.select_only(&id);
                keys.took = Some(id);
            }
        } else if let Some(id) = ring {
            keys.holds = has(id);
        } else if self.active.is_some() {
            keys.holds = false;
        }
    }

    /// Whether the user may be typing ahead of the camera, or into a terminal that has just ended.
    fn expects_text(&self) -> bool {
        self.active.as_ref().is_some_and(|id| {
            self.camera_flying() || self.live.get(id).is_some_and(|l| l.detail == Some(Detail::Interactive))
        })
    }

    /// Whether this terminal can be typed in where the camera is, or where it is going.
    pub(super) fn readable_ahead(&self, id: &str) -> bool {
        self.readable_from(id, self.heading())
    }

    pub(super) fn readable_from(&self, id: &str, camera: Camera) -> bool {
        let w = self.doc.current();
        w.session(id).filter(|s| !w.is_hidden(s)).is_some_and(|s| {
            let readable = self.settings.blocks.readable.pixels();
            camera.visible(self.view.w, self.view.h).intersects(&s.rect)
                && detail(self.card_at(s, camera.zoom), readable, None) == Detail::Interactive
        })
    }

    /// While an object is edited, its control reads a text only after a press in the same frame has ended
    /// the edit. What comes after a change from typing to a press, or back, waits for the next frame.
    /// `seen` came before `new` for the same frame.
    pub(super) fn keep_order(&mut self, ctx: &egui::Context, seen: &[Event], new: &mut Vec<Event>) {
        let waiting = !self.later.is_empty();
        self.later.append(new);
        if waiting && !seen.is_empty() || !self.later.is_empty() && !self.actions.is_empty() {
            // The frame before theirs has not been drawn yet, or an action that may give the keyboard to
            // someone else has not run.
            ctx.request_repaint();
            return;
        }
        std::mem::swap(&mut self.later, new);
        if self.editing.is_none() {
            return;
        }
        let first = |of: fn(&Event) -> bool| seen.iter().chain(&*new).position(of);
        let typed = first(|e| {
            matches!(e, Event::Key { pressed: true, .. } | Event::Text(_) | Event::Ime(_) | Event::Paste(_))
        });
        let pressed = first(|e| matches!(e, Event::PointerButton { pressed: true, .. }));
        if let (Some(typed), Some(pressed)) = (typed, pressed) {
            self.later = new.split_off(typed.max(pressed).saturating_sub(seen.len()));
            ctx.request_repaint();
        }
    }

    /// Who gets the next key.
    fn taker(&self, ctx: &egui::Context) -> Taker {
        match (self.keyboard_target(ctx), self.edited_object()) {
            (Some(id), _) => Taker::Terminal(id),
            (None, Some(id)) => Taker::Object(id),
            (None, None) => Taker::Interface,
        }
    }

    /// Ends the word of an input method when the keyboard goes to someone else.
    pub(super) fn end_word(&mut self, ctx: &egui::Context) {
        let taker = self.taker(ctx);
        if let Some(w) = &mut self.word
            && w.left.is_none()
            && w.begun != taker
        {
            w.left = Some(Instant::now());
            ctx.memory_mut(|m| m.interrupt_ime());
        }
    }

    pub(super) fn route_keyboard(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if !input.focused {
            // Another window gets the releases.
            self.keys_down.clear();
        }
        let has_keys = input
            .events
            .iter()
            .any(|e| matches!(e, Event::Key { .. } | Event::Text(_) | Event::Ime(_) | Event::Paste(_)));
        if !has_keys {
            return;
        }
        let taker = self.taker(ctx);
        let target = if let Taker::Terminal(id) = &taker { Some(id.clone()) } else { None };
        let edited = matches!(taker, Taker::Object(_));
        let control =
            ctx.memory(|m| m.focused()).is_some() || egui::Popup::is_any_open(ctx) || self.panel_keys();
        let field = edited || self.dialog.is_some() || ctx.text_edit_focused();
        // Meant for the active terminal, which cannot take it now.
        let lost = target.is_none() && !field && !control && self.expects_text();
        let owner = if target.is_some() {
            Owner::Typing
        } else if field {
            Owner::Field
        } else if control || lost {
            Owner::Window
        } else {
            Owner::Canvas
        };
        let mut swallow_text = false;
        let mut kept = Vec::with_capacity(input.events.len());
        let mut events = std::mem::take(&mut input.events).into_iter().peekable();
        while let Some(e) = events.next() {
            if let Event::Key { key, physical_key, pressed: false, .. } = &e {
                // egui must see the release of every key that it saw pressed.
                let pressed_for = self.keys_down.remove(&place(*key, *physical_key));
                if matches!(pressed_for.as_ref().unwrap_or(&taker), Taker::Interface | Taker::Object(_)) {
                    kept.push(e);
                }
                continue;
            }
            if let Event::Key { key, physical_key, pressed: true, modifiers, .. } = &e {
                // The event itself does not tell a repeated press.
                let place = place(*key, *physical_key);
                let first = self.keys_down.get(&place).cloned();
                let action = self.settings.action_for(*key, *modifiers, owner);
                let action = action.or_else(|| canvas_clipboard(*key, *modifiers, owner));
                let action = action.filter(|_| self.dialog.is_none());
                if first.is_none() {
                    let to = if action.is_some() { Taker::Shortcut } else { taker.clone() };
                    self.keys_down.insert(place, to);
                }
                swallow_text = true;
                if let Some(a) = action {
                    let repeats = match a {
                        Action::ZoomIn | Action::ZoomOut => true,
                        // Text goes on in a terminal. Objects would pile up.
                        Action::Paste => !self.canvas_has_keyboard(),
                        _ => false,
                    };
                    if first.is_none() || repeats {
                        match a {
                            // The control that edits a text has its own copy and paste.
                            Action::Copy if edited => kept.push(Event::Copy),
                            // Not in the terminal that the intervention mode has just moved to.
                            Action::Paste if self.intervention_holds_keys() => {}
                            Action::Paste if edited => {
                                kept.extend(self.clipboard_text().map(Event::Paste));
                            }
                            a => self.actions.push(a),
                        }
                    }
                    // The action may give the keyboard to someone else, so the keys that follow wait for it.
                    if first.is_none() && !repeats {
                        events.next_if(|e| matches!(e, Event::Text(_)));
                        self.later.splice(0..0, events);
                        ctx.request_repaint();
                        break;
                    }
                    continue;
                }
                // What is typed in, a menu and a panel that has the keyboard are above the others.
                let above = target.is_some() || field || egui::Popup::is_any_open(ctx) || self.panel_keys();
                let escape = *key == Key::Escape && *modifiers == Modifiers::NONE && first.is_none();
                if escape && !above && (self.dismiss() || self.escape_intervention()) {
                    self.keys_down.insert(place, Taker::Shortcut);
                    continue;
                }
                let elsewhere = first.as_ref().is_some_and(|f| *f != taker);
                // One press of a control for each press of the key.
                let again = first.is_some() && target.is_none() && !ctx.text_edit_focused();
                if elsewhere
                    || (again && matches!(key, Key::Enter | Key::Space))
                    || (lost && *key == Key::Tab)
                {
                    continue;
                }
                swallow_text = false;
            }
            match &e {
                Event::Ime(ImeEvent::Preedit { text, .. }) if !text.is_empty() => {
                    let taken = taker != Taker::Interface || ctx.text_edit_focused();
                    self.word = taken.then(|| Word { begun: taker.clone(), left: None });
                }
                // winit empties the composition before it hands over a word, and also when there is none.
                Event::Ime(ImeEvent::Preedit { .. })
                    if !matches!(events.peek(), Some(Event::Ime(ImeEvent::Commit(_)))) =>
                {
                    self.word = None;
                }
                Event::Ime(ImeEvent::Commit(text)) => {
                    let word = self.word.take().filter(|w| w.left.is_none_or(|t| t.elapsed() < LAST_WORD));
                    match word.map(|w| w.begun).filter(|b| *b != taker) {
                        // A click has moved the keyboard since.
                        Some(Taker::Terminal(id)) => {
                            self.send(&id, text.as_bytes());
                            continue;
                        }
                        // egui has left the word in the text as it was.
                        Some(_) => continue,
                        None => {}
                    }
                }
                _ => {}
            }
            match (&target, e) {
                (Some(_), Event::Key { key, physical_key, pressed: true, .. })
                    if self.intervention_holds_keys() =>
                {
                    // Held down past the delay, it still goes nowhere.
                    self.keys_down.insert(place(key, physical_key), Taker::Shortcut);
                }
                (Some(_), Event::Text(_) | Event::Paste(_) | Event::Ime(ImeEvent::Commit(_)))
                    if self.intervention_holds_keys() => {}
                (Some(id), e) => {
                    if let Some(e) = self.terminal_event(id, e, &mut swallow_text) {
                        kept.push(e);
                    }
                }
                (None, Event::Key { key, pressed: true, modifiers, .. })
                    if modifiers.ctrl && !modifiers.alt && !modifiers.shift && clipboard_key(key) =>
                {
                    // The integration leaves these to us because Ctrl+C belongs to terminals.
                    match key {
                        Key::C => kept.push(Event::Copy),
                        Key::X => kept.push(Event::Cut),
                        _ => kept.extend(self.clipboard_text().map(Event::Paste)),
                    }
                }
                (None, Event::Text(_)) if std::mem::take(&mut swallow_text) => {}
                (None, e) => kept.push(e),
            }
        }
        input.events = kept;
    }

    /// Closes the topmost of Orbit's own transient surfaces, or leaves the tool that moves the view. Tells
    /// whether there was one.
    fn dismiss(&mut self) -> bool {
        self.find.take().is_some()
            || std::mem::take(&mut self.queue_open)
            || std::mem::take(&mut self.launch.open)
            || std::mem::take(&mut self.reopen.open)
            || self.filter.take().is_some()
            || std::mem::take(&mut self.canvas.tool) == Tool::Pan
    }

    /// Consumes an event for terminal `id`, or hands it back when it is not keyboard input.
    fn terminal_event(&mut self, id: &str, e: Event, swallow_text: &mut bool) -> Option<Event> {
        match e {
            Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
                *swallow_text = false;
                let place = place(key, physical_key);
                // Down to the program again without a key for it, only while the history is in view.
                if key == Key::End
                    && modifiers.ctrl
                    && !modifiers.shift
                    && !modifiers.alt
                    && let Some(t) = self.terminal(id)
                    && t.with(|t| t.grid().display_offset()) > 0
                {
                    t.scroll_by(Scroll::Bottom);
                    self.keys_down.insert(place, Taker::Shortcut);
                    return None;
                }
                if modifiers == Modifiers::NONE && key == Key::Escape {
                    // Escape first dismisses Orbit's own transient surfaces.
                    if self.dismiss() {
                        self.keys_down.insert(place, Taker::Shortcut);
                        return None;
                    }
                }
                if modifiers.ctrl && !modifiers.alt && !modifiers.shift {
                    let selected =
                        key == Key::C && self.terminal(id).is_some_and(|t| t.selected_text().is_some());
                    if selected {
                        self.copy();
                        self.keys_down.insert(place, Taker::Shortcut);
                        if let Some(t) = self.terminal(id) {
                            t.clear_selection();
                        }
                        return None;
                    }
                    if key == Key::V && self.clipboard_text().is_some() {
                        self.paste();
                        return None;
                    }
                }
                let claude = self.doc.current().session(id).is_some_and(|s| s.kind.is_claude());
                let peer = if claude { Peer::Claude } else { Peer::Console };
                let bytes = self.terminal(id).and_then(|t| encode_key(key, modifiers, t.mode(), peer));
                if let Some(b) = bytes {
                    let sends = key == Key::Enter && modifiers == Modifiers::NONE;
                    let clears = key == Key::C && modifiers.ctrl;
                    self.intervention_saw_typing(id, None, sends || clears);
                    // Alt+letter was sent as an escape sequence; its text must not follow.
                    *swallow_text = modifiers.alt;
                    self.send(id, &b);
                    if claude && answers_prompt(key) {
                        self.note_answer(id);
                    }
                }
                None
            }
            Event::Key { .. } => None,
            Event::Text(t) | Event::Ime(ImeEvent::Commit(t)) => {
                if !std::mem::take(swallow_text) {
                    self.send(id, t.as_bytes());
                    self.intervention_saw_typing(id, Some(&t), false);
                    if t.len() == 1 && t.as_bytes()[0].is_ascii_digit() {
                        self.note_answer(id);
                    }
                }
                None
            }
            Event::Ime(_) => None,
            Event::Paste(_) => {
                self.paste();
                None
            }
            e => Some(e),
        }
    }

    pub(super) fn send(&mut self, id: &str, bytes: &[u8]) {
        if self.terminal(id).is_some_and(|t| t.send(bytes).is_err()) {
            self.error("The terminal is not accepting input");
        }
    }

    fn note_answer(&self, id: &str) {
        let waiting = self
            .doc
            .current()
            .session(id)
            .is_some_and(|s| matches!(self.status(s).kind, Kind::Permission | Kind::Question));
        if waiting && let Some(h) = &self.hub {
            h.user_answered(id);
        }
    }
}

/// What tells a key from the others while it is down: the layout or the modifiers may change its name.
fn place(key: Key, physical: Option<Key>) -> Key {
    physical.unwrap_or(key)
}

/// On the canvas the usual keys copy and paste objects.
fn canvas_clipboard(k: Key, m: Modifiers, owner: Owner) -> Option<Action> {
    let plain = owner == Owner::Canvas && m.ctrl && !m.alt && !m.shift;
    match k {
        Key::C if plain => Some(Action::Copy),
        Key::V if plain => Some(Action::Paste),
        _ => None,
    }
}

fn clipboard_key(k: Key) -> bool {
    matches!(k, Key::C | Key::X | Key::V)
}

/// Keys that close one of Claude's dialogs. Digits arrive as text.
fn answers_prompt(k: Key) -> bool {
    matches!(k, Key::Enter | Key::Escape)
}
