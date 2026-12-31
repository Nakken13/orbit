//! Clipboard: copying from terminals, pasting into them, and their own writes. Copies of objects.

use super::App;
use super::dialogs::Dialog;
use crate::geometry::{bounds, free_slot};
use crate::model::Item;
use crate::objects::clip::{self, Refusal};

impl App {
    /// Copies the text selected in the active terminal, or the selected objects.
    pub(super) fn copy(&mut self) {
        if self.canvas_has_keyboard() {
            self.copy_objects();
            return;
        }
        let text = self.active.as_ref().and_then(|id| self.live.get(id)?.term.as_ref()?.selected_text());
        if let Some(t) = text {
            self.set_clipboard(t);
        }
    }

    pub(super) fn set_clipboard(&mut self, text: String) {
        if self.test_clipboard.is_some() {
            self.test_clipboard = Some(text);
            return;
        }
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        let ok = self.clipboard.as_mut().is_some_and(|c| c.set_text(text).is_ok());
        if !ok {
            self.error("The clipboard is in use by another program");
        }
    }

    pub(super) fn clipboard_text(&mut self) -> Option<String> {
        if self.test_clipboard.is_some() {
            return self.test_clipboard.clone();
        }
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()?.get_text().ok().filter(|t| !t.is_empty())
    }

    /// Terminals are left out: a copy would show their folders and commands to every program.
    fn copy_objects(&mut self) {
        let chosen = |i: Item<'_>| match i {
            Item::Object(o) if self.selection.contains(&o.id) => Some(o.clone()),
            _ => None,
        };
        let objects: Vec<_> = self.doc.current().stack().into_iter().filter_map(chosen).collect();
        if objects.is_empty() {
            return;
        }
        match clip::encode(objects.iter()) {
            Some(text) => self.set_clipboard(text),
            None => self.error("These objects are too large to copy together"),
        }
    }

    /// Places copied objects near the middle of the view, arranged as they were.
    pub(super) fn paste_objects(&mut self) {
        let Some(text) = self.clipboard_text() else { return };
        let mut objects = match clip::decode(&text) {
            Ok(objects) => objects,
            Err(why) => {
                self.info(match why {
                    Refusal::Foreign => "The clipboard holds no objects",
                    Refusal::Newer => "These objects were copied from a newer Orbit",
                    Refusal::TooLarge => "These objects are too large to paste together",
                });
                return;
            }
        };
        let Some(area) = bounds(objects.iter().map(|o| o.rect)) else { return };
        let taken: Vec<_> = self.doc.current().items().map(|i| i.rect()).collect();
        let middle = self.heading().visible(self.view.w, self.view.h).center();
        let to = free_slot((area.w, area.h), middle, &taken);
        for o in &mut objects {
            o.rect = o.rect.translated(to.x - area.x, to.y - area.y);
        }
        self.selection = objects.iter().map(|o| o.id.clone()).collect();
        self.selected_group = None;
        self.add_objects(objects);
        self.reveal_area(to);
    }

    /// Pastes into the active terminal, or places copied objects on the canvas. Text that a shell
    /// would run line by line asks first.
    pub(super) fn paste(&mut self) {
        if self.canvas_has_keyboard() {
            self.paste_objects();
            return;
        }
        let Some(id) = self.active.clone() else { return };
        let Some(text) = self.clipboard_text() else { return };
        let Some(t) = self.terminal(&id) else { return };
        let mode = t.mode();
        if crate::terminal::input::paste_needs_confirmation(&text, mode) {
            self.dialog = Some(Dialog::Paste { id, text });
        } else if mode.contains(alacritty_terminal::term::TermMode::BRACKETED_PASTE) {
            self.paste_now(&id, &text);
        } else {
            // A trailing line break would run the command before the user has seen it.
            self.paste_now(&id, text.trim_end_matches(['\r', '\n']));
        }
    }

    pub(super) fn paste_now(&mut self, id: &str, text: &str) {
        let sent = self.terminal(id).map(|t| t.send(&crate::terminal::input::encode_paste(text, t.mode())));
        if matches!(sent, Some(Err(_))) {
            self.error("The terminal did not accept the text");
        }
    }

    /// Applies clipboard writes of the terminal in use and discards everyone else's. Runs before
    /// input, so clicking a terminal cannot release a write it made earlier.
    pub(super) fn collect_clipboard(&mut self, focused: bool) {
        let mut accepted = None;
        for (id, l) in &self.live {
            if let Some(text) = l.term.as_ref().and_then(|t| t.take_clipboard())
                && focused
                && self.active.as_ref() == Some(id)
            {
                accepted = Some(text);
            }
        }
        if let Some(text) = accepted.filter(|_| self.settings.terminal_clipboard) {
            self.set_clipboard(text);
            self.info("Copied from the terminal");
        }
    }
}
