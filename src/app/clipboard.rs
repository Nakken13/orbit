//! Clipboard: copying from terminals, pasting into them, and their own writes. Copies of objects.

use alacritty_terminal::term::TermMode;

use super::App;
use super::dialogs::Dialog;
use crate::geometry::bounds;
use crate::model::Item;
use crate::objects::Content;
use crate::objects::clip::{self, Refusal};

impl App {
    /// Copies the text selected in the active terminal, or the selected objects.
    pub(super) fn copy(&mut self) {
        match self.active.clone() {
            _ if self.canvas_has_keyboard() => self.copy_objects(),
            Some(id) => self.copy_text(&id),
            None => {}
        }
    }

    /// Copies the text selected in this terminal.
    pub(super) fn copy_text(&mut self, id: &str) {
        if let Some(text) = self.terminal(id).and_then(|t| t.selected_text()) {
            self.set_clipboard(text);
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
        let terminals = self.doc.current().sessions.iter().any(|s| self.selection.contains(&s.id));
        if objects.is_empty() {
            if terminals {
                self.info("Terminals cannot be copied. Duplicate makes another one");
            }
            return;
        }
        match clip::encode(objects.iter()) {
            Some(text) => {
                self.set_clipboard(text);
                if terminals {
                    self.info("Copied without the terminals");
                }
            }
            None => self.error("These objects are too large to copy together"),
        }
    }

    /// Places copied objects near the middle of the view, arranged as they were. Another text becomes a
    /// note.
    pub(super) fn paste_objects(&mut self) {
        let Some(text) = self.clipboard_text() else { return };
        let middle = self.view_middle();
        let mut objects = match clip::decode(&text) {
            Ok(objects) => objects,
            Err(Refusal::Foreign) if !text.trim().is_empty() => {
                self.paste_note(&text, middle);
                return;
            }
            Err(why) => {
                self.info(match why {
                    Refusal::Foreign => "The clipboard holds no text",
                    Refusal::Damaged => "The copied objects cannot be read",
                    Refusal::Newer => "These objects were copied from a newer Orbit",
                    Refusal::TooLarge => "These objects are too large to paste together",
                });
                return;
            }
        };
        // Any program can write a copy: only a file that a canvas already shows is linked again.
        let known: Vec<&Content> =
            self.doc.workspaces.iter().flat_map(|w| &w.objects).map(|o| &o.content).collect();
        let all = objects.len();
        objects.retain(|o| !o.content.is_linked_file() || known.contains(&&o.content));
        if objects.len() < all {
            self.info("Linked files cannot be pasted: add them with Markdown file…");
        }
        let Some(area) = bounds(objects.iter().map(|o| o.rect)) else { return };
        let to = self.doc.current().free_slot((area.w, area.h), middle);
        for o in &mut objects {
            o.rect = o.rect.translated(to.x - area.x, to.y - area.y);
        }
        self.select_copies(objects.iter().map(|o| o.id.clone()).collect());
        self.add_objects(objects);
        self.reveal_area(to);
    }

    /// Pastes into the active terminal, or places copied objects or a note on the canvas.
    pub(super) fn paste(&mut self) {
        match self.active.clone() {
            _ if self.canvas_has_keyboard() => self.paste_objects(),
            // Nothing is pasted into a terminal that the camera is leaving.
            Some(id) if self.readable_ahead(&id) => self.paste_into(id),
            _ => {}
        }
    }

    /// Text that a shell would run line by line asks first.
    pub(super) fn paste_into(&mut self, id: String) {
        let Some(text) = self.clipboard_text() else { return };
        let Some(t) = self.terminal(&id) else { return };
        let mode = t.mode();
        if crate::terminal::input::paste_needs_confirmation(&text, mode) {
            self.dialog = Some(Dialog::Paste { id, text });
        } else if mode.contains(TermMode::BRACKETED_PASTE) {
            self.paste_now(&id, &text, mode);
        } else {
            // A trailing line break would run the command before the user has seen it.
            self.paste_now(&id, text.trim_end_matches(['\r', '\n']), mode);
        }
    }

    /// Writes a text as a paste, for a terminal in this mode. Tells whether the terminal took it.
    pub(super) fn paste_now(&mut self, id: &str, text: &str, mode: TermMode) -> bool {
        let sent = self.terminal(id).map(|t| t.send(&crate::terminal::input::encode_paste(text, mode)));
        if matches!(sent, Some(Err(_))) {
            self.error("The terminal did not accept the text");
        }
        let sent = matches!(sent, Some(Ok(_)));
        if sent {
            self.intervention_saw_typing(id, Some(text), false);
        }
        sent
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
