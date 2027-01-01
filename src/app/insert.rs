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
use crate::letters::{joins, unseen};
use crate::terminal::input::encode_paste;
use crate::theme::{self, border, radius, space};

/// Claude Code replaces a longer paste by a short mark on its screen. It does not document from which size,
/// so the preview only says that it may.
const LONG: (usize, usize) = (3, 800);
/// Height of the field in lines, and characters that fit in one.
const ROWS: (usize, usize) = (3, 14);
const COLUMNS: usize = 60;
/// In bytes. Laying out a longer text would hold the window up, and an impatient second Enter would then
/// reach the terminal and send it.
const MOST: usize = 256 * 1024;

/// A text on its way to a terminal.
pub struct Draft {
    target: String,
    /// Where the text comes from, in words.
    origin: String,
    text: String,
    facts: Facts,
    /// The field is left out for a text that was too long from the start.
    shown: bool,
    /// Stays the same while the user types, so that nothing moves.
    rows: usize,
    /// The program and the conversation that the user saw.
    run: Option<u64>,
    conversation: Option<String>,
}

/// What the checks need to know of a text, looked up once for each change of it.
struct Facts {
    lines: usize,
    tab: bool,
    blank: bool,
    /// Claude Code may show it shortened.
    long: bool,
    /// In bytes.
    size: usize,
}

impl Facts {
    fn of(text: &str) -> Self {
        let text = text.trim_end_matches('\n');
        let lines = text.split('\n').count();
        Self {
            lines,
            tab: text.contains('\t'),
            blank: text.trim().is_empty(),
            long: lines > LONG.0 || text.chars().count() > LONG.1,
            size: text.len(),
        }
    }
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
            facts: Facts::of(&text),
            shown: text.len() <= MOST,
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
            // At a limit Claude may offer choices. After an answer that was only inferred, the request may
            // still be on the screen.
            matches!(s.kind, Kind::Unknown | Kind::Limited) || s.kind == Kind::Working && s.inferred
        });
        let ((ok, copy, cancel), dismissed) = modal(ctx, 500.0, |ui| {
            title(ui, &format!("Insert into {name}"));
            hint(ui, format!("{}, {}", d.origin, count(d.facts.lines, "line")));
            if d.shown {
                field(ui, d);
            }
            if let Some(why) = &refusal {
                note(ui, why, theme::WAITING);
            } else {
                if unsure {
                    let why = format!("Orbit cannot tell whether {name} asks something. Look at it first.");
                    note(ui, why, theme::WAITING);
                }
                if claude && d.facts.long {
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
        // In front and whole: the user reads there what the next Enter sends. The view moves only if it must.
        let here = self.doc.current().session(&d.target).filter(|_| self.readable_ahead(&d.target));
        match here.map(|s| s.rect) {
            Some(rect) if self.type_in(&d.target, rect) => {}
            // All of a terminal larger than the view would be too small to type in.
            Some(_) => self.type_from(&d.target, self.heading()),
            None => self.focus_session(&d.target),
        }
        true
    }

    /// Why this text cannot go into its terminal now.
    fn refusal(&self, d: &Draft, mode: TermMode) -> Option<String> {
        let Some((_, s)) = self.doc.locate(&d.target) else {
            return Some("This terminal was closed. The text can still be copied.".into());
        };
        // First, since it also explains why the text is not shown.
        if d.facts.size > MOST {
            let (size, most) = (d.facts.size.div_ceil(1024), MOST / 1024);
            return Some(format!(
                "This text is too long to insert: {size} KB of at most {most}. Copy it instead."
            ));
        }
        let name = &s.name;
        if self.live.get(&d.target).map(|l| l.run) != d.run {
            return Some(format!(
                "{name} was restarted after this text was prepared. Copy it to keep your changes."
            ));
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
        if d.facts.blank {
            return Some("There is no text to insert.".into());
        }
        if mode.contains(TermMode::BRACKETED_PASTE) {
            return None;
        }
        // Without marks around it, the program takes the text for keys.
        let effect = if d.facts.lines > 1 {
            if s.kind.is_claude() { "each line break would send it" } else { "each line break would run it" }
        } else if d.facts.tab {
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
        d.facts = Facts::of(&d.text);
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
    let seen = |c: &char| matches!(c, '\n' | '\t') || !c.is_control() && !unseen(*c);
    // Counted in what is left: a letter taken out must not divide a long row into short ones.
    let mut joined = 0;
    let few = |c: &char| {
        joined = if joins(*c) { joined + 1 } else { 0 };
        joined <= JOINED
    };
    let text = text.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}'], "\n");
    text.chars().filter(seen).filter(few).collect()
}

/// Most letters in a row that only join others: a longer row could carry a hidden message.
const JOINED: usize = 2;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;
    use crate::model::{Kind as Program, Session};

    #[test]
    fn a_hidden_row_of_joining_letters_does_not_survive() {
        // What is taken out from between them must not make the rest look like two short rows.
        for between in ["\u{200b}", "\u{1b}", "\u{3164}", "\u{fffb}"] {
            let text = format!("a\u{200d}\u{200d}{between}\u{200d}\u{200d}b");
            assert_eq!(clean(&text), "a\u{200d}\u{200d}b", "{between:?}");
        }
        assert_eq!(clean("a\u{180b}\u{180c}\u{180d}\u{180f}b"), "a\u{180b}\u{180c}b");
    }

    #[test]
    fn letters_that_no_font_shows_are_taken_out() {
        for c in [
            '\u{34f}',
            '\u{115f}',
            '\u{1160}',
            '\u{17b4}',
            '\u{17b5}',
            '\u{3164}',
            '\u{ffa0}',
            '\u{fff0}',
            '\u{fff9}',
            '\u{fffb}',
            '\u{1bca0}',
            '\u{1bca3}',
            '\u{1d173}',
            '\u{1d17a}',
            '\u{e0041}',
        ] {
            assert_eq!(clean(&format!("a{c}b")), "ab", "{c:?}");
        }
        // A format character with a sign of its own, and the sign for an unknown letter.
        assert_eq!(clean("\u{600}\u{fffd}"), "\u{600}\u{fffd}");
    }

    /// A program can end, or ask, between the drawing of the button and its click.
    #[test]
    fn the_last_check_comes_before_the_write() {
        let dir = std::env::temp_dir().join(format!("orbit-insert-{}", crate::platform::uuid_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = Context::default();
        let mut app = App::with_dir(&ctx, dir.clone());
        let s = Session::new("one", Program::Claude, None, Rect::new(0.0, 0.0, 400.0, 300.0));
        let id = s.id.clone();
        app.doc.current_mut().sessions.push(s);
        app.insert(&id, "text", "From a test");
        let Some(Dialog::Insert(d)) = app.dialog.take() else { panic!("no preview") };
        let before = app.notices();
        assert!(!app.insert_now(&d));
        // Without the check the write itself would fail and say so.
        assert_eq!(app.notices(), before);
        eframe::App::on_exit(&mut app, None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
