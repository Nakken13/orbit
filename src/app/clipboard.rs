//! Clipboard: copying from terminals, pasting into them, and their own writes.

use super::App;
use super::dialogs::Dialog;

impl App {
    pub(super) fn copy(&mut self) {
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

    /// Pastes into the active terminal. Text that a shell would run line by line asks first.
    pub(super) fn paste(&mut self) {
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
