//! Puts text into a terminal without sending it. Every feature with a text for a terminal comes here: the
//! user sees the target and the exact text, can edit it, and presses Enter in the terminal themselves.

use alacritty_terminal::term::TermMode;
use eframe::egui::{
    Context, Frame, Id, ScrollArea, Sense, StrokeKind, TextEdit, TextStyle, Ui, UiBuilder, vec2,
};

use super::App;
use super::controls::{Button, actions, answer};
use super::dialogs::{Dialog, Outcome, modal, title};
use super::status::{Kind, count};
use super::widgets::{hint, line, note};
use crate::terminal::input::encode_paste;
use crate::theme::{self, border, radius, space};

/// Claude Code replaces a longer paste by a short mark on its screen. It does not document from which size,
/// so the preview only says that it may.
const LONG: (usize, usize) = (3, 800);
/// Height of the field in lines, and characters that fit in one.
const ROWS: (usize, usize) = (3, 14);
const COLUMNS: usize = 60;

/// A text on its way to a terminal.
pub struct Draft {
    target: String,
    /// Where the text comes from, in words.
    origin: String,
    text: String,
    /// Stays the same while the user types, so that nothing moves.
    rows: usize,
    /// The program and the conversation that the user saw.
    run: Option<u64>,
    conversation: Option<String>,
}

impl App {
    /// Shows `text` before it goes into the terminal `target`. `origin` tells where it comes from, as in
    /// "From the prompt Review".
    pub fn insert(&mut self, target: &str, text: &str, origin: &str) {
        let text = ready(text);
        let rows = text.lines().map(|l| 1 + l.chars().count() / COLUMNS).sum::<usize>();
        self.dialog = Some(Dialog::Insert(Box::new(Draft {
            target: target.to_owned(),
            origin: origin.to_owned(),
            rows: rows.clamp(ROWS.0, ROWS.1),
            text,
            run: self.live.get(target).map(|l| l.run),
            conversation: self.conversation(target),
        })));
    }

    pub(super) fn insert_dialog(&mut self, ctx: &Context, d: &mut Draft) -> Outcome {
        // A session that is starting may not have told its conversation yet.
        d.conversation = d.conversation.take().or_else(|| self.conversation(&d.target));
        let session = self.doc.locate(&d.target).map(|(_, s)| s);
        let name = session.map_or("a closed terminal", |s| &s.name);
        let claude = session.is_some_and(|s| s.kind.is_claude());
        let refusal = self.refusal(d, self.mode(&d.target));
        let unsure = session.map(|s| self.status(s)).is_some_and(|s| {
            // An answer that was only inferred: the request may still be on the screen.
            s.kind == Kind::Unknown || s.kind == Kind::Working && s.inferred
        });
        let ((ok, copy, cancel), dismissed) = modal(ctx, 500.0, |ui| {
            title(ui, &format!("Insert into {name}"));
            let lines = d.text.split('\n').count();
            hint(ui, format!("{}, {}", d.origin, count(lines, "line")));
            field(ui, d);
            if let Some(why) = &refusal {
                note(ui, why, theme::WAITING);
            } else {
                if unsure {
                    let why = format!("Orbit cannot tell whether {name} asks something. Look at it first.");
                    note(ui, why, theme::WAITING);
                }
                if claude && (lines > LONG.0 || d.text.chars().count() > LONG.1) {
                    hint(ui, "Claude Code may show this text shortened. It gets all of it.");
                }
                hint(ui, "This does not send it. Press Enter in the terminal to do that.");
            }
            let mut r = (false, false, false);
            actions(ui, |ui| {
                r.0 = answer(ui, "Insert", refusal.as_deref());
                r.1 = Button::new("Copy text").show(ui).clicked();
                r.2 = Button::new("Cancel").show(ui).clicked();
            });
            r
        });
        if copy {
            self.set_clipboard(ready(&d.text));
        }
        let done = ok && self.insert_now(d);
        if done || cancel || dismissed { Outcome::Close } else { Outcome::Keep }
    }

    /// Writes the text, unless something changed since the dialog was drawn.
    fn insert_now(&mut self, d: &Draft) -> bool {
        // Read once: what is checked is what the text is encoded for.
        let mode = self.mode(&d.target);
        if self.refusal(d, mode).is_some() {
            return false;
        }
        let bytes = encode_paste(&ready(&d.text), mode);
        if !self.terminal(&d.target).is_some_and(|t| t.send(&bytes).is_ok()) {
            self.error("The terminal did not accept the text");
            return false;
        }
        if self.doc.current().session(&d.target).is_some() && self.readable_ahead(&d.target) {
            self.select_only(&d.target);
            self.give_keyboard(&d.target);
        } else {
            self.focus_session(&d.target);
        }
        true
    }

    /// Why this text cannot go into its terminal now.
    fn refusal(&self, d: &Draft, mode: TermMode) -> Option<String> {
        let Some((_, s)) = self.doc.locate(&d.target) else {
            return Some("This terminal was closed. The text can still be copied.".into());
        };
        let name = &s.name;
        if self.live.get(&d.target).map(|l| l.run) != d.run {
            return Some(format!("{name} was restarted after this text was prepared. Insert it again."));
        }
        let now = self.conversation(&d.target);
        if now.is_some() && now != d.conversation {
            return Some(format!("{name} has another conversation since this text was prepared."));
        }
        match self.status(s).kind {
            Kind::Stopped | Kind::Failed | Kind::Exited => return Some(format!("{name} is not running.")),
            Kind::Launching | Kind::Starting => return Some(format!("{name} is still starting.")),
            Kind::Permission => {
                return Some(format!("{name} is waiting for a permission. Answer it in the terminal first."));
            }
            Kind::Question => {
                return Some(format!("{name} is waiting for your answer. Give it in the terminal first."));
            }
            _ => {}
        }
        let text = ready(&d.text);
        if text.trim().is_empty() {
            return Some("There is no text to insert.".into());
        }
        if mode.contains(TermMode::BRACKETED_PASTE) {
            return None;
        }
        // Without marks around it, the program takes the text for keys.
        let effect = if text.contains('\n') {
            if s.kind.is_claude() { "each line break would send it" } else { "each line break would run it" }
        } else if text.contains('\t') {
            "a tab would act as a key"
        } else {
            return None;
        };
        Some(format!("{name} does not tell pasted text from typed text: {effect}. Copy it instead."))
    }

    fn mode(&self, id: &str) -> TermMode {
        self.terminal(id).map_or(TermMode::NONE, |t| t.mode())
    }

    /// The one that Claude reports now, also before its first prompt.
    fn conversation(&self, id: &str) -> Option<String> {
        self.hub.as_ref()?.view(id)?.snapshot.session
    }
}

/// Not `controls::text_area`, which fills a frame of any height and can then always be scrolled.
fn field(ui: &mut Ui, d: &mut Draft) {
    let height = d.rows as f32 * ui.text_style_height(&TextStyle::Monospace) + 2.0 * space::S;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height.ceil()), Sense::hover());
    let edge = line(ui.ctx(), border::NORMAL, theme::BORDER);
    ui.painter().rect(r, radius::CONTROL, theme::CANVAS, edge, StrokeKind::Inside);
    let edit = TextEdit::multiline(&mut d.text)
        .id(Id::unique("insertion"))
        .font(TextStyle::Monospace)
        .frame(Frame::NONE.inner_margin(space::S))
        .desired_width(r.width())
        .desired_rows(d.rows);
    let mut inside = ui.new_child(UiBuilder::new().max_rect(r));
    if ScrollArea::vertical().show(&mut inside, |ui| ui.add(edit).changed()).inner {
        d.text = clean(&d.text);
    }
}

/// What arrives: without line breaks at the end, which could send it.
fn ready(text: &str) -> String {
    let mut text = clean(text);
    text.truncate(text.trim_end_matches('\n').len());
    text
}

/// Without what a terminal would obey and what the preview could not show.
fn clean(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| !hidden(*c)).collect()
}

fn hidden(c: char) -> bool {
    match c {
        '\n' | '\t' => false,
        // Marks that change the direction of what follows, and letters that no font draws.
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{e0000}'..='\u{e007f}' => true,
        c => c.is_control(),
    }
}
