//! Columns of cards. A card is one text: its first line is the title, and lines such as `- [ ] step` are
//! its checklist. Nothing moves a card but the user.

use serde::{Deserialize, Serialize};

use super::{Text, item};

/// Most columns of one board. More would be too narrow to read.
pub const MOST_COLUMNS: usize = 12;

const FIRST: [&str; 3] = ["To do", "Doing", "Done"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Saved", into = "Saved")]
pub struct Board {
    /// At least one.
    columns: Vec<Column>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    /// On one line.
    pub name: Text,
    #[serde(default)]
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub text: Text,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    columns: Vec<Column>,
}

impl TryFrom<Saved> for Board {
    type Error = &'static str;

    fn try_from(saved: Saved) -> Result<Self, Self::Error> {
        Board::from_columns(saved.columns).ok_or("not the columns of a board")
    }
}

impl From<Board> for Saved {
    fn from(board: Board) -> Self {
        Self { columns: board.columns }
    }
}

impl Card {
    pub fn title(&self) -> &str {
        self.text.as_str().split('\n').next().unwrap_or_default()
    }

    /// The first line after the title that says something and is no step.
    pub fn summary(&self) -> &str {
        let lines = self.text.as_str().split('\n').skip(1);
        let mut said = lines.filter(|l| !l.trim().is_empty() && !is_step(l));
        said.next().unwrap_or_default().trim()
    }

    /// How many steps are done, and how many there are.
    pub fn progress(&self) -> (usize, usize) {
        let steps = self.text.as_str().split('\n').skip(1).filter(|l| is_step(l));
        let states = steps.filter_map(item).filter(|(_, words)| !words.trim().is_empty());
        states.fold((0, 0), |(done, all), (checked, _)| (done + usize::from(checked), all + 1))
    }
}

/// Where the sign between the brackets of a step is. A line with only a dash is words.
fn sign(line: &str) -> Option<usize> {
    let rest = line.trim_start();
    let mark = ["- ", "* ", "+ "].iter().find(|mark| rest.starts_with(**mark))?;
    let boxed = &rest[mark.len()..];
    let known = ["[ ]", "[x]", "[X]"].iter().any(|b| boxed.starts_with(b));
    let ends = matches!(boxed.as_bytes().get(3), None | Some(b' '));
    (known && ends).then(|| line.len() - boxed.len() + 1)
}

fn is_step(line: &str) -> bool {
    sign(line).is_some()
}

/// The line with the other state, or made a step when it is none.
pub fn checked(line: &str) -> String {
    let Some(at) = sign(line) else { return format!("- [ ] {line}") };
    let other = if line[at..].starts_with(' ') { "x" } else { " " };
    format!("{}{other}{}", &line[..at], &line[at + 1..])
}

/// A card or the head of a column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spot {
    pub column: usize,
    /// `None` for the head.
    pub card: Option<usize>,
}

impl Default for Board {
    fn default() -> Self {
        let column = |name: &str| Column { name: Text::new(name).expect("short"), cards: Vec::new() };
        Self { columns: FIRST.map(column).into() }
    }
}

impl Board {
    /// `None` without a column, with too many, or with a name of several lines.
    pub fn from_columns(columns: Vec<Column>) -> Option<Self> {
        let one_line = |c: &Column| !c.name.as_str().contains(['\n', '\r']);
        let fits = (1..=MOST_COLUMNS).contains(&columns.len()) && columns.iter().all(one_line);
        fits.then_some(Self { columns })
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    pub fn card(&self, column: usize, card: usize) -> Option<&Card> {
        self.columns.get(column)?.cards.get(card)
    }

    pub fn cards(&self) -> usize {
        self.columns.iter().map(|c| c.cards.len()).sum()
    }

    /// The nearest spot that there is.
    pub fn clamp(&self, spot: Spot) -> Spot {
        let column = spot.column.min(self.columns.len() - 1);
        let len = self.columns[column].cards.len();
        let card = spot.card.filter(|_| len > 0).map(|c| c.min(len - 1));
        Spot { column, card }
    }

    /// Puts a card at a place, or at the end of a column that has less. Returns where it is.
    pub fn insert(&mut self, column: usize, at: usize, card: Card) -> Spot {
        let column = column.min(self.columns.len() - 1);
        let cards = &mut self.columns[column].cards;
        let at = at.min(cards.len());
        cards.insert(at, card);
        Spot { column, card: Some(at) }
    }

    pub fn take(&mut self, column: usize, card: usize) -> Option<Card> {
        let cards = &mut self.columns.get_mut(column)?.cards;
        (card < cards.len()).then(|| cards.remove(card))
    }

    /// Moves a card before the one that is at `at` now, in the same column or another one.
    pub fn move_card(&mut self, from: (usize, usize), column: usize, at: usize) -> Option<Spot> {
        let card = self.take(from.0, from.1)?;
        let at = at - usize::from(column == from.0 && at > from.1);
        Some(self.insert(column, at, card))
    }

    pub fn set_text(&mut self, column: usize, card: usize, text: Text) {
        if let Some(c) = self.columns.get_mut(column).and_then(|c| c.cards.get_mut(card)) {
            c.text = text;
        }
    }

    pub fn rename(&mut self, column: usize, name: &str) {
        let name = name.replace(['\n', '\r'], " ");
        if let (Some(c), Some(name)) = (self.columns.get_mut(column), Text::new(&name)) {
            c.name = name;
        }
    }

    /// A new one at the end. `None` when there are as many as there may be.
    pub fn add_column(&mut self, name: &str) -> Option<usize> {
        if self.columns.len() >= MOST_COLUMNS {
            return None;
        }
        self.columns.push(Column { name: Text::new(name)?, cards: Vec::new() });
        Some(self.columns.len() - 1)
    }

    pub fn move_column(&mut self, from: usize, to: usize) {
        if from < self.columns.len() && to < self.columns.len() {
            let column = self.columns.remove(from);
            self.columns.insert(to, column);
        }
    }

    /// Removes a column. Its cards go to the end of `keep`, named by its place now, or with it. The last
    /// column stays.
    pub fn remove_column(&mut self, column: usize, keep: Option<usize>) -> bool {
        let len = self.columns.len();
        if len < 2 || column >= len || keep.is_some_and(|k| k == column || k >= len) {
            return false;
        }
        let gone = self.columns.remove(column);
        if let Some(k) = keep {
            self.columns[k - usize::from(k > column)].cards.extend(gone.cards);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::{Content, MAX_TEXT};

    fn card(text: &str) -> Card {
        Card { text: Text::new(text).unwrap() }
    }

    /// Titles of the cards, column by column.
    fn shown(b: &Board) -> String {
        let column = |c: &Column| c.cards.iter().map(Card::title).collect::<Vec<_>>().join(" ");
        b.columns().iter().map(column).collect::<Vec<_>>().join("|")
    }

    fn filled() -> Board {
        let mut b = Board::default();
        for t in ["a", "b", "c"] {
            b.insert(0, usize::MAX, card(t));
        }
        b.insert(1, 0, card("d"));
        b
    }

    #[test]
    fn a_new_board_has_three_empty_columns() {
        let b = Board::default();
        let names: Vec<_> = b.columns().iter().map(|c| c.name.as_str()).collect();
        assert_eq!((names, b.cards()), (vec!["To do", "Doing", "Done"], 0));
    }

    #[test]
    fn a_card_has_a_title_words_and_steps() {
        let c = card("Ship\n\n- [x] build\n- [ ] sign\n- [ ] \n- a dash\nthen rest");
        assert_eq!((c.title(), c.summary(), c.progress()), ("Ship", "- a dash", (1, 2)));
        assert_eq!(card("- [ ] only").progress(), (0, 0), "the first line is the title");
        assert_eq!((card("").title(), card("").summary()), ("", ""));
    }

    #[test]
    fn a_line_is_checked_in_the_form_that_it_has() {
        for (line, new) in [
            ("a", "- [ ] a"),
            ("- [ ] a", "- [x] a"),
            ("  * [X] a", "  * [ ] a"),
            ("+ [ ]", "+ [x]"),
            ("- [x]done", "- [ ] - [x]done"),
        ] {
            assert_eq!(checked(line), new, "{line}");
        }
    }

    #[test]
    fn a_card_moves_within_and_between_columns() {
        let mut b = filled();
        assert_eq!(b.move_card((0, 0), 0, 2), Some(Spot { column: 0, card: Some(1) }));
        assert_eq!(shown(&b), "b a c|d|");
        b.move_card((0, 1), 0, 0);
        assert_eq!(shown(&b), "a b c|d|");
        assert_eq!(b.move_card((0, 2), 2, 9), Some(Spot { column: 2, card: Some(0) }));
        assert_eq!(shown(&b), "a b|d|c");
        assert_eq!(b.move_card((2, 5), 0, 0), None);
    }

    #[test]
    fn a_column_goes_with_its_cards_or_without() {
        let mut b = filled();
        assert!(b.remove_column(0, Some(2)));
        assert_eq!(shown(&b), "d|a b c");
        assert!(b.remove_column(1, None));
        assert_eq!(shown(&b), "d");
        assert!(!b.remove_column(0, None), "the last one stays");
        let mut b = filled();
        assert!(!b.remove_column(0, Some(0)));
        assert!(b.remove_column(1, Some(0)));
        assert_eq!(shown(&b), "a b c d|");
    }

    #[test]
    fn columns_are_renamed_reordered_and_limited() {
        let mut b = filled();
        b.rename(0, "a\nb");
        assert_eq!(b.columns()[0].name.as_str(), "a b");
        b.move_column(0, 2);
        assert_eq!(shown(&b), "d||a b c");
        while b.add_column("more").is_some() {}
        assert_eq!(b.columns().len(), MOST_COLUMNS);
    }

    #[test]
    fn a_spot_that_is_gone_becomes_the_nearest() {
        let b = filled();
        assert_eq!(b.clamp(Spot { column: 0, card: Some(9) }), Spot { column: 0, card: Some(2) });
        assert_eq!(b.clamp(Spot { column: 9, card: Some(0) }), Spot { column: 2, card: None });
    }

    #[test]
    fn a_board_is_saved_as_columns_of_texts() {
        let mut b = Board::default();
        b.insert(0, 0, card("a\n- [ ] x"));
        let content = Content::Board(b);
        let json = serde_json::to_string(&content).unwrap();
        let start = r#"{"kind":"board","columns":[{"name":"To do","cards":[{"text":"a\n- [ ] x"}]},"#;
        assert!(json.starts_with(start), "{json}");
        assert_eq!(serde_json::from_str::<Content>(&json).unwrap(), content);
    }

    #[test]
    fn a_board_that_breaks_the_rules_is_kept_as_it_is() {
        let long = "x".repeat(MAX_TEXT + 1);
        for columns in [
            String::new(),
            r#"{"name":"a\nb"}"#.into(),
            format!(r#"{{"name":"a","cards":[{{"text":"{long}"}}]}}"#),
            vec![r#"{"name":"a"}"#; MOST_COLUMNS + 1].join(","),
        ] {
            let json = format!(r#"{{"kind":"board","columns":[{columns}]}}"#);
            let read: Content = serde_json::from_str(&json).unwrap();
            assert!(matches!(&read, Content::Unknown(raw) if raw.json() == json), "{json:.60}");
        }
    }

    #[test]
    fn the_limit_is_for_each_card_not_for_the_board() {
        let mut b = Board::default();
        let most = "x".repeat(MAX_TEXT);
        for _ in 0..3 {
            b.insert(0, 0, card(&most));
        }
        let json = serde_json::to_string(&Content::Board(b)).unwrap();
        assert!(matches!(serde_json::from_str::<Content>(&json).unwrap(), Content::Board(_)));
    }
}
