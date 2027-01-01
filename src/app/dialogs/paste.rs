//! Preview of a paste that a shell would run line by line.

use eframe::egui::{self, Context, RichText, ScrollArea};

use super::{Outcome, modal, title};
use crate::app::App;
use crate::app::controls::{Button, actions, safe};
use crate::letters::{joins, unseen};
use crate::theme::{self, radius, space};

const PASTE_COLUMNS: usize = 56;

impl App {
    pub(super) fn paste_dialog(&mut self, ctx: &Context, id: &str, content: &str) -> Outcome {
        let lines = content.lines().count();
        let ((ok, cancel), dismissed) = modal(ctx, 460.0, |ui| {
            title(ui, &format!("Paste {lines} lines?"));
            ui.label("This shell runs each line as soon as it arrives.");
            let frame = egui::Frame::new().fill(theme::CANVAS);
            frame.corner_radius(radius::CONTROL).inner_margin(space::S).show(ui, |ui| {
                // Everything is shown, with control characters visible: this is what will run.
                let rows = paste_rows(content);
                ui.spacing_mut().item_spacing.y = 0.0;
                ScrollArea::vertical().max_height(180.0).show_rows(ui, 17.0, rows.len(), |ui, range| {
                    ui.set_width(ui.available_width());
                    for r in &rows[range] {
                        let shown: String = r.chars().map(visible_char).collect();
                        ui.add(
                            egui::Label::new(RichText::new(shown).monospace().color(theme::TEXT)).extend(),
                        );
                    }
                });
            });
            let mut r = (false, false);
            actions(ui, |ui| {
                r.0 = Button::main("Paste").show(ui).clicked();
                // Enter right after pasting is a habit, and here it would run every line.
                r.1 = safe(ui, "Cancel");
            });
            r
        });
        if ok {
            self.paste_now(id, content);
        }
        if ok || cancel || dismissed { Outcome::Close } else { Outcome::Keep }
    }
}

/// Lines of a paste, long ones folded, borrowing from the text.
fn paste_rows(text: &str) -> Vec<&str> {
    let mut rows = Vec::new();
    for mut line in text.split(['\n', '\r']) {
        while let Some((cut, _)) = line.char_indices().nth(PASTE_COLUMNS) {
            rows.push(&line[..cut]);
            line = &line[cut..];
        }
        rows.push(line);
    }
    rows
}

fn visible_char(c: char) -> char {
    match c {
        '\t' => ' ',
        '\0'..='\x1f' => char::from_u32(0x2400 + c as u32).unwrap_or('?'),
        c if c.is_control() => '\u{fffd}',
        // Direction overrides could make text read differently from what runs.
        c if unseen(c) || joins(c) => '\u{fffd}',
        c => c,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn paste_preview_hides_nothing() {
        let long = "x".repeat(200);
        let text = format!("a\n{long}\nrm\x1b\u{202e}z");
        let rows = super::paste_rows(&text);
        assert_eq!(rows.concat(), text.replace('\n', ""));
        assert!(rows.iter().all(|r| r.chars().count() <= super::PASTE_COLUMNS));
        assert_eq!("\x1b\u{202e}z".chars().map(super::visible_char).collect::<String>(), "␛\u{fffd}z");
        for c in ['\u{200c}', '\u{200d}', '\u{fe0f}', '\u{180b}', '\u{3164}', '\u{1bca0}'] {
            assert_eq!(super::visible_char(c), '\u{fffd}', "{c:?}");
        }
    }
}
