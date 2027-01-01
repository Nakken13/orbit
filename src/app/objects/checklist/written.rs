//! The text of a checklist while it is edited, and the state of each line of it.

use crate::objects::{Checklist, item};

/// What an edit has made of a list.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Written {
    pub text: String,
    /// One for each line, the title included.
    pub done: Vec<bool>,
    /// The ends of the selection in characters, the one that moves last.
    pub caret: [usize; 2],
}

fn count(text: &[u8]) -> usize {
    text.iter().filter(|b| **b == b'\n').count()
}

impl Written {
    pub fn of(list: &Checklist) -> Self {
        let text = list.text().as_str().to_owned();
        let done = std::iter::once(false).chain(list.items().map(|(_, done)| done)).collect();
        let end = text.chars().count();
        Self { text, done, caret: [end, end] }
    }

    pub fn list(&self, look: &Checklist) -> Option<Checklist> {
        let mut list = Checklist::new(&self.text, &self.done[1..])?;
        (list.size, list.accent) = (look.size, look.accent);
        Some(list)
    }

    fn byte(&self, char: usize) -> usize {
        self.text.char_indices().nth(char).map_or(self.text.len(), |(at, _)| at)
    }

    /// The selection in bytes.
    fn range(&self) -> (usize, usize) {
        let ends = self.caret.map(|c| self.byte(c));
        (ends[0].min(ends[1]), ends[0].max(ends[1]))
    }

    /// The first and the last line of the selection. One that ends before a line leaves it out.
    pub fn chosen(&self) -> (usize, usize) {
        let (from, to) = self.range();
        let text = self.text.as_bytes();
        let to = if to > from && text[to - 1] == b'\n' { to - 1 } else { to };
        (count(&text[..from]), count(&text[..to]))
    }

    /// The same after an edit that made `text` of it. Each item keeps its state; new ones are open. An edit
    /// replaces one part of a text and leaves the caret behind it, which tells equal lines apart.
    /// `selected`: that part was the selection, if it ends with it.
    pub fn edited(&self, text: String, caret: [usize; 2], selected: bool) -> Self {
        // Only from another program: the control and a paste know one kind of line break.
        let text = if text.contains('\r') { text.replace('\r', " ") } else { text };
        let mut new = Self { text, done: Vec::new(), caret };
        let (was, is) = (self.text.as_bytes(), new.text.as_bytes());
        let behind = new.byte(caret[0].max(caret[1]));
        let same = if was.ends_with(&is[behind..]) {
            is.len() - behind
        } else {
            was.iter().rev().zip(is.iter().rev()).take_while(|(a, b)| a == b).count()
        };
        let (was_end, is_end) = (was.len() - same, is.len() - same);
        let start = was[..was_end].iter().zip(&is[..is_end]).take_while(|(a, b)| a == b).count();
        // What replaces a selection may begin like it.
        let (from, to) = self.range();
        let start = if selected && from < to && to == was_end { start.min(from) } else { start };
        let (first, last) = (count(&was[..start]), count(&was[..was_end]));
        // What is left of the first line before the edit, and of the last one behind it.
        let head = start > 0 && was[start - 1] != b'\n';
        let tail = was.get(was_end).is_some_and(|b| *b != b'\n');
        let mut done = self.done[..first].to_vec();
        match count(&is[start..is_end]) {
            0 => done.push(self.done[if head || !tail { first } else { last }]),
            added => {
                let empty = !head && !tail && start == was_end;
                done.push((head || empty) && self.done[first]);
                done.extend(std::iter::repeat_n(false, added - 1));
                done.push(tail && (!head || last != first) && self.done[last]);
            }
        }
        done.extend(&self.done[last + 1..]);
        done[0] = false;
        new.done = done;
        new
    }

    /// The same with `pasted` in place of the selection. Its lines become items, with their state when they
    /// have one.
    pub fn pasted(&self, pasted: &str) -> Self {
        let (start, end) = self.range();
        let begins = start == 0 || self.text.as_bytes()[start - 1] == b'\n';
        let ends = matches!(self.text.as_bytes().get(end), None | Some(b'\n'));
        let several = pasted.contains('\n');
        let mut new: Vec<(Option<bool>, &str)> = Vec::new();
        // Whole lines do not join the words beside them.
        if !begins && pasted.starts_with('\n') {
            new.push((None, ""));
        }
        for line in pasted.split('\n').filter(|l| !several || !l.trim().is_empty()) {
            let words = if several { line.trim_end() } else { line };
            // In the middle of a line it is a text like any other.
            let read = item(line).filter(|_| begins || !new.is_empty());
            if start == 0 && end == self.text.len() && new.is_empty() && read.is_some() {
                // An item is no title.
                new.push((None, ""));
            }
            new.push(read.map_or((None, words), |(done, words)| (Some(done), words)));
        }
        if !ends && pasted.ends_with('\n') {
            new.push((None, ""));
        }
        let words = new.iter().map(|(_, words)| *words).collect::<Vec<_>>().join("\n");
        let caret = self.caret[0].min(self.caret[1]) + words.chars().count();
        let text = format!("{}{words}{}", &self.text[..start], &self.text[end..]);
        let mut all = self.edited(text, [caret, caret], true);
        let first = count(&self.text.as_bytes()[..start]);
        for (n, (done, _)) in new.iter().enumerate().filter(|(n, _)| first + n > 0) {
            all.done[first + n] = done.unwrap_or(all.done[first + n]);
        }
        all
    }

    /// The same with the other state for the chosen items: done, unless all of them are.
    pub fn checked(&self, (first, last): (usize, usize)) -> Self {
        let mut new = self.clone();
        let Some(chosen) = new.done.get_mut(first.max(1)..=last) else { return new };
        let done = !chosen.iter().all(|d| *d);
        chosen.fill(done);
        new
    }

    /// The same with the chosen items one place higher or lower. The title stays first.
    pub fn moved(&self, (first, last): (usize, usize), up: bool) -> Option<Self> {
        let last_free = if up { self.done.len() } else { self.done.len() - 1 };
        if first < if up { 2 } else { 1 } || last >= last_free {
            return None;
        }
        let mut lines: Vec<&str> = self.text.split('\n').collect();
        let mut done = self.done.clone();
        let (from, to) = if up { (first - 1, last) } else { (first, last + 1) };
        // The neighbour goes to the other side of them.
        let by = lines[if up { from } else { to }].chars().count() + 1;
        if up {
            lines[from..=to].rotate_left(1);
            done[from..=to].rotate_left(1);
        } else {
            lines[from..=to].rotate_right(1);
            done[from..=to].rotate_right(1);
        }
        let text = lines.join("\n");
        // A selection up to the start of the next line has none to go to at the end.
        let end = text.chars().count();
        let caret = self.caret.map(|c| if up { c - by } else { (c + by).min(end) });
        Some(Self { text, done, caret })
    }

    /// The same with the caret behind the words of a line.
    pub fn at_end_of(&self, line: usize) -> Self {
        let before: usize = self.text.split('\n').take(line + 1).map(|l| l.chars().count() + 1).sum();
        Self { caret: [before - 1; 2], ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::{Note, Text};

    /// Written like a note, with `|` where the caret is, or at both ends of the selection.
    fn written(text: &str) -> Written {
        let note = Note::from(Text::new(text).unwrap());
        let mut w = Written::of(&Checklist::from_note(&note).unwrap());
        let ends: Vec<usize> =
            w.text.chars().enumerate().filter(|(_, c)| *c == '|').map(|(i, _)| i).collect();
        w.text = w.text.replace('|', "");
        w.caret = [ends[0], ends.last().unwrap() - (ends.len() - 1)];
        w
    }

    /// What the control makes of `new` in place of the selection.
    fn typed(text: &str, new: &str) -> Written {
        let w = written(text);
        let [from, to] = w.caret;
        let all = format!("{}{new}{}", &w.text[..w.byte(from)], &w.text[w.byte(to)..]);
        let caret = from + new.chars().count();
        w.edited(all, [caret, caret], true)
    }

    fn done(w: &Written) -> String {
        let state = |(l, d): (&str, &bool)| format!("{l}{}", if *d { "+" } else { "" });
        w.text.split('\n').zip(&w.done).map(state).collect::<Vec<_>>().join("/")
    }

    #[test]
    fn items_keep_their_state_whatever_is_typed() {
        for (before, new, after) in [
            ("P\n- [x] a|\n- [ ] b", "\n", "P/a+//b"),
            ("P\n- [x] |a\n- [ ] b", "\n", "P//a+/b"),
            ("P\n- [x] a|b\n- [ ] c", "\n", "P/a+/b/c"),
            ("P\n- [x] a\n- [x] |b", "x", "P/a+/xb+"),
            // Backspace: the selection is the line break.
            ("P\n- [x] a|\n- [ ] |", "", "P/a+"),
            ("P\n- [ ] a|\n- [x] |b", "", "P/ab"),
            ("P\n- [x] |\n- [ ] |b", "", "P/b"),
            ("P|\n- [x] |a", "", "Pa"),
            // Equal lines.
            ("P\n- [x] |a\n- [ ] |a", "", "P/a"),
            ("P\n- [x] a|\n- [ ] a|", "", "P/a+"),
            ("P\n- [x] a\n- [ ] |a", "a\n", "P/a+/a/a"),
            // Over several items.
            ("P\n- [x] a|a\n- [ ] b\n- [x] c|c\n- [x] d", "é", "P/aéc+/d+"),
            ("P\n- [x] |a\n- [ ] b\n- [x] c|c", "1\n2", "P/1/2c+"),
            ("P|", "\n", "P/"),
            // The new line is not the one that went.
            ("P\n- [ ] a|\n- [x] b|", "\n", "P/a/"),
            ("P\n- [x] |", "\n", "P/+/"),
            ("P\n- [ ] a|", "\rb", "P/a b"),
        ] {
            assert_eq!(done(&typed(before, new)), after, "{before:?} with {new:?}");
        }
    }

    #[test]
    fn a_change_that_the_caret_does_not_explain_keeps_what_it_can() {
        let w = written("P\n- [x] a\n- [ ] b\n- [x] c|");
        assert_eq!(done(&w.edited("P\na\nx\nc".into(), [1, 1], true)), "P/a+/x/c+");
    }

    #[test]
    fn a_paste_brings_states_and_no_blank_items() {
        for (before, new, after) in [
            ("P\n- [ ] |", "- [x] a\n\n- [ ] b\nc\n", "P/a+/b/c"),
            ("P\n- [x] a|", "- b", "P/a- b+"),
            ("P\n- [x] a| c\n- [ ] d", "x\n- [x] y", "P/ax+/y c+/d"),
            ("|", "Plan\n- [x] a", "Plan/a+"),
            ("|", "- [x] a\n- [ ] b", "/a+/b"),
            ("|", " words", " words"),
            // Whole lines beside words, as Shift+Down selects them.
            ("P\n- [x] |b", "x\ny\n", "P/x/y/b+"),
            ("P\n- [x] b|", "\nx\ny", "P/b+/x/y"),
            ("P\n- [x] b|c", "\n- [x] x\n", "P/b+/x+/c"),
        ] {
            assert_eq!(done(&written(before).pasted(new)), after, "{before:?} with {new:?}");
        }
    }

    #[test]
    fn several_items_move_together_within_the_list() {
        let w = written("P\n- [x] a\n- [ ] b|b\n- [x] c|\n- [ ] d");
        let up = w.moved(w.chosen(), true).unwrap();
        assert_eq!(done(&up), "P/bb/c+/a+/d");
        assert_eq!(up.chosen(), (1, 2));
        assert_eq!(up.moved(up.chosen(), true), None);
        let down = w.moved(w.chosen(), false).unwrap();
        assert_eq!((done(&down).as_str(), down.chosen()), ("P/a+/d/bb/c+", (3, 4)));
        assert_eq!(down.moved(down.chosen(), false), None);
        assert_eq!(down.moved((3, 4), true).unwrap(), w);
        assert_eq!(written("P|\n- [ ] a").moved((0, 0), false), None, "the title");
    }

    #[test]
    fn a_selection_that_ends_before_an_item_leaves_it_out() {
        let w = written("P\n- [ ] a\n- [ ] |b\n- [ ] |c");
        assert_eq!(done(&w.checked(w.chosen())), "P/a/b+/c");
        let down = w.moved(w.chosen(), false).unwrap();
        assert_eq!((done(&down).as_str(), down.chosen()), ("P/a/c/b", (3, 3)));
        assert!(down.caret[1] <= down.text.chars().count());
        assert_eq!(done(&w.moved(w.chosen(), true).unwrap()), "P/b/a/c");
        assert_eq!(w.moved((9, 9), true), None, "an item that is gone");
        assert_eq!(w.checked((9, 9)), w);
    }
}
