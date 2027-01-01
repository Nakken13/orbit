//! A short list of steps with a title. Only the user checks a step.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{MAX_TEXT, Note, Text, TextSize};

const OPEN: &str = "- [ ] ";
const DONE: &str = "- [x] ";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Saved", into = "Saved")]
pub struct Checklist {
    /// The title, then one line for each item. One text, so that it is laid out and written in as one.
    text: Text,
    /// One for each item.
    done: Arc<[bool]>,
    /// Counted once: it shows in every frame, at every zoom.
    progress: (usize, usize),
    pub size: TextSize,
    /// Color of the paper, as for a note.
    pub accent: Option<u8>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    title: String,
    items: Vec<Item>,
    #[serde(default)]
    size: TextSize,
    #[serde(default)]
    accent: Option<u8>,
}

#[derive(Serialize, Deserialize)]
struct Item {
    text: String,
    #[serde(default)]
    done: bool,
}

/// The state and the words of an item written with `- [ ]`. A line with only a dash is an open one.
pub fn item(line: &str) -> Option<(bool, &str)> {
    let line = line.trim_start();
    let rest = ["- ", "* ", "+ "].iter().find_map(|mark| line.strip_prefix(mark))?;
    for (sign, done) in [("[ ]", false), ("[x]", true), ("[X]", true)] {
        if let Some(words) = rest.strip_prefix(sign) {
            if words.is_empty() {
                return Some((done, words));
            }
            if let Some(words) = words.strip_prefix(' ') {
                return Some((done, words));
            }
        }
    }
    Some((false, rest))
}

/// Whether a title would be read as an item, or as one with a mark before it.
fn needs_mark(title: &str) -> bool {
    item(title.trim_start_matches('\\')).is_some()
}

impl Checklist {
    /// From a title and items on lines of their own. Items without a state are open. `None` when it is too
    /// long, as the note that it can become has to fit in one object, or has line breaks of another kind.
    pub fn new(text: &str, done: &[bool]) -> Option<Self> {
        let items = text.matches('\n').count();
        let done: Arc<[bool]> = (0..items).map(|i| done.get(i).copied().unwrap_or_default()).collect();
        let mark = usize::from(needs_mark(text.split('\n').next().unwrap_or_default()));
        let fits = text.len() + items * OPEN.len() + mark <= MAX_TEXT;
        let text = Text::new(text).filter(|_| fits && !text.contains('\r'))?;
        let progress = (0, 0);
        Some(Self { text, done, progress, size: TextSize::default(), accent: None }.counted())
    }

    /// The first line is the title, unless it is an item. The others are items; blank ones are left out.
    pub fn from_note(note: &Note) -> Option<Self> {
        let mut lines = note.text.as_str().split(['\n', '\r']).filter(|l| !l.trim().is_empty()).peekable();
        let title = lines.next_if(|l| item(l).is_none()).unwrap_or_default().trim();
        let title = title.strip_prefix('\\').filter(|t| needs_mark(t)).unwrap_or(title);
        let (mut text, mut done) = (title.to_owned(), Vec::new());
        for line in lines {
            let (checked, words) = item(line).unwrap_or((false, line.trim()));
            text.push('\n');
            text.push_str(words);
            done.push(checked);
        }
        Some(Self { size: note.size, accent: note.accent, ..Self::new(&text, &done)? })
    }

    /// A title that would be read as an item gets a backslash, as in Markdown.
    pub fn to_note(&self) -> Note {
        let mark = if needs_mark(self.title()) { "\\" } else { "" };
        let title = Some(format!("{mark}{}", self.title())).filter(|t| !t.is_empty());
        let items = self.items().map(|(words, done)| format!("{}{words}", if done { DONE } else { OPEN }));
        let text = title.into_iter().chain(items).collect::<Vec<_>>().join("\n");
        let text = Text::new(&text).expect("a checklist is no longer than its note may be");
        Note { text, size: self.size, accent: self.accent }
    }

    /// The title, then one line for each item.
    pub fn text(&self) -> &Text {
        &self.text
    }

    pub fn title(&self) -> &str {
        self.text.as_str().split('\n').next().unwrap_or_default()
    }

    /// Words of each item, and whether it is done.
    pub fn items(&self) -> impl Iterator<Item = (&str, bool)> {
        self.text.as_str().split('\n').skip(1).zip(self.done.iter().copied())
    }

    /// How many are done, and how many there are. Items without words do not count.
    pub fn progress(&self) -> (usize, usize) {
        self.progress
    }

    fn counted(mut self) -> Self {
        let said = self.items().filter(|(words, _)| !words.trim().is_empty());
        self.progress = said.fold((0, 0), |(done, all), (_, checked)| (done + usize::from(checked), all + 1));
        self
    }

    /// The same with the other state for one item.
    pub fn toggled(&self, item: usize) -> Self {
        let turn = |(i, done): (usize, &bool)| *done != (i == item);
        Self { done: self.done.iter().enumerate().map(turn).collect(), ..self.clone() }.counted()
    }
}

impl TryFrom<Saved> for Checklist {
    type Error = &'static str;

    fn try_from(saved: Saved) -> Result<Self, Self::Error> {
        let mut text = saved.title;
        let mut breaks = text.contains(['\n', '\r']);
        for i in &saved.items {
            breaks |= i.text.contains(['\n', '\r']);
            text.push('\n');
            text.push_str(&i.text);
        }
        if breaks {
            return Err("a line break inside an item");
        }
        let done: Vec<bool> = saved.items.iter().map(|i| i.done).collect();
        let list = Self::new(&text, &done).ok_or("checklist too long")?;
        Ok(Self { size: saved.size, accent: saved.accent, ..list })
    }
}

impl From<Checklist> for Saved {
    fn from(c: Checklist) -> Self {
        let item = |(text, done): (&str, bool)| Item { text: text.to_owned(), done };
        Self {
            title: c.title().to_owned(),
            items: c.items().map(item).collect(),
            size: c.size,
            accent: c.accent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::Content;

    fn note(text: &str) -> Note {
        Text::new(text).unwrap().into()
    }

    fn list(text: &str) -> Checklist {
        Checklist::from_note(&note(text)).unwrap()
    }

    fn items(c: &Checklist) -> Vec<(&str, bool)> {
        c.items().collect()
    }

    #[test]
    fn a_note_becomes_a_title_and_items() {
        let c = list("Release plan\n- [x] Merge\n- [ ] Tell support");
        assert_eq!(c.title(), "Release plan");
        assert_eq!(items(&c), [("Merge", true), ("Tell support", false)]);
    }

    #[test]
    fn other_ways_to_write_a_list_are_read_too() {
        let c = list("\n  Plan \n\n* [X] a\n  + [ ] b\n- c\n  d\n- [ ]\n- [ ]e\n1. f");
        assert_eq!(c.title(), "Plan");
        let expected = [("a", true), ("b", false), ("c", false), ("d", false)];
        assert_eq!(items(&c)[..4], expected);
        assert_eq!(items(&c)[4..], [("", false), ("[ ]e", false), ("1. f", false)]);
        assert_eq!(list("- [ ] a\nb").title(), "", "an item is no title");
        assert_eq!(items(&list("- [ ] a\nb")).len(), 2);
        assert_eq!(items(&list(" \n")), []);
    }

    #[test]
    fn both_conversions_keep_text_order_state_and_look() {
        for text in [
            "Plan\n- [x] a\n- [ ] b\n- [x] a",
            "- [ ] no title",
            "Only a title",
            "",
            "Décision\n- [ ]  - [x] 日本語 \n- [ ] \n- [x] - dash",
        ] {
            let made = Note { size: TextSize::Large, accent: Some(4), ..note(text) };
            let c = Checklist::from_note(&made).unwrap();
            assert_eq!(c.to_note(), made, "{text}");
            assert_eq!(Checklist::from_note(&c.to_note()).unwrap(), c, "{text}");
        }
    }

    #[test]
    fn a_title_that_looks_like_an_item_stays_a_title() {
        for title in ["- Plan", "- [x] Plan", " * a", "\\- Plan", "\\ a", "\\\\- [ ] b"] {
            let c = Checklist::new(&format!("{title}\nstep"), &[true]).unwrap();
            let back = Checklist::from_note(&c.to_note()).unwrap();
            assert_eq!((back.title(), items(&back)), (title, vec![("step", true)]));
        }
        assert_eq!(Checklist::new("- a", &[]).unwrap().to_note().text.as_str(), "\\- a", "as in Markdown");
        let most = format!("- {}", "x".repeat(MAX_TEXT - 3));
        assert!(Checklist::new(&most, &[]).unwrap().to_note().text.as_str().len() == MAX_TEXT);
        assert_eq!(Checklist::new(&format!("{most}x"), &[]), None);
    }

    #[test]
    fn line_breaks_of_windows_end_a_line() {
        let c = list("Plan\r\n- [x] a\r\n- [ ] b\r");
        assert_eq!((c.title(), items(&c)), ("Plan", vec![("a", true), ("b", false)]));
        assert_eq!(Checklist::new("a\rb", &[]), None);
    }

    #[test]
    fn progress_does_not_count_empty_items() {
        assert_eq!(list("Plan\n- [x] a\n- [ ] b\n- [ ] \n- [x]  ").progress(), (1, 2));
        assert_eq!(list("Plan").progress(), (0, 0));
    }

    #[test]
    fn one_item_changes_its_state() {
        let c = list("Plan\n- [x] a\n- [ ] b");
        assert_eq!(items(&c.toggled(1)), [("a", true), ("b", true)]);
        assert_eq!(items(&c.toggled(0)), [("a", false), ("b", false)]);
        assert_eq!(c.toggled(2), c, "no such item");
    }

    #[test]
    fn a_checklist_is_saved_as_title_and_items() {
        let c = Checklist { accent: Some(1), ..list("Plan\n- [x] a\n- [ ] b") };
        let json = serde_json::to_string(&Content::Checklist(c.clone())).unwrap();
        let expected = r#"{"kind":"checklist","title":"Plan","items":[{"text":"a","done":true},{"text":"b","done":false}],"size":"small","accent":1}"#;
        assert_eq!(json, expected);
        assert_eq!(serde_json::from_str::<Content>(&json).unwrap(), Content::Checklist(c));
    }

    #[test]
    fn a_checklist_that_breaks_the_rules_is_kept_as_it_is() {
        let long = "x".repeat(MAX_TEXT);
        for (title, item) in [("a\\nb", "c"), ("a", "b\\nc"), ("a", "b\\rc"), ("a", &long)] {
            let json = format!(r#"{{"kind":"checklist","title":"{title}","items":[{{"text":"{item}"}}]}}"#);
            let read: Content = serde_json::from_str(&json).unwrap();
            assert!(matches!(&read, Content::Unknown(raw) if raw.json() == json), "{json:.60}");
        }
    }

    #[test]
    fn a_checklist_is_never_longer_than_its_note_may_be() {
        // Each item is written with a line break and "- [ ] ".
        let most = (MAX_TEXT - 1) / 8;
        let text = |n: usize| format!("t{}", "\na".repeat(n));
        let c = Checklist::new(&text(most), &[]).unwrap();
        assert!(c.to_note().text.as_str().len() <= MAX_TEXT);
        assert_eq!(items(&c).len(), most);
        assert_eq!(Checklist::new(&text(most + 1), &[]), None);
        assert_eq!(Checklist::from_note(&note(&text(most + 1))), None);
    }
}
