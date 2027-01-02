//! Literal search in the screen and the history of a terminal.
//!
//! The matches are counted on a thread that holds the terminal for a few lines at a time, so that neither
//! the interface nor the program waits for the whole history.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionRange, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};
use alacritty_terminal::term::{Term, TermMode};
use parking_lot::{FairMutex, Mutex};

use super::{Emulator, Signals};

/// Most matches that are counted.
pub const MOST: usize = 1000;
/// Lines read for each time the terminal is held by the count.
const SLICE: usize = 200;
/// Rest between two holds. Without it the count takes the lock again before a waiting thread wakes.
const GAP: Duration = Duration::from_micros(200);
/// Most rows of a wrapped line that are read beyond what was asked for.
const WRAPPED: i32 = 100;
/// Least time between two counts of a terminal that keeps printing.
const RECOUNT: Duration = Duration::from_millis(500);

/// A literal query as an expression. `None` when there is nothing to look for.
fn pattern(query: &str, match_case: bool) -> Option<RegexSearch> {
    if query.is_empty() {
        return None;
    }
    let mut expression = String::from(if match_case { "(?-i)" } else { "(?i)" });
    for c in query.chars() {
        if r"\.+*?()|[]{}^$#&-~/".contains(c) {
            expression.push('\\');
        }
        expression.push(c);
    }
    RegexSearch::new(&expression).ok()
}

/// First row of the wrapped line of `line`.
fn first_row<T>(term: &Term<T>, mut line: Line) -> Line {
    let lowest = term.topmost_line().max(line - WRAPPED);
    while line > lowest && term.grid()[line - 1i32][term.last_column()].flags.contains(Flags::WRAPLINE) {
        line -= 1;
    }
    line
}

/// Last row of the wrapped line of `line`.
fn last_row<T>(term: &Term<T>, mut line: Line) -> Line {
    let highest = term.bottommost_line().min(line + WRAPPED);
    while line < highest && term.grid()[line][term.last_column()].flags.contains(Flags::WRAPLINE) {
        line += 1;
    }
    line
}

/// Matches from the row `first` to the row `last`, both whole.
fn between<'a, T>(
    term: &'a Term<T>,
    regex: &'a mut RegexSearch,
    first: Line,
    last: Line,
) -> RegexIter<'a, T> {
    let (from, to) = (Point::new(first, Column(0)), Point::new(last, term.last_column()));
    RegexIter::new(from, to, Direction::Right, term, regex)
}

/// Matches that touch the viewport.
pub(super) fn in_view<T>(term: &Term<T>, regex: &mut RegexSearch) -> Vec<Match> {
    let top = Line(-(term.grid().display_offset() as i32));
    let bottom = top + (term.screen_lines() as i32 - 1);
    between(term, regex, first_row(term, top), last_row(term, bottom))
        .filter(|m| m.end().line >= top && m.start().line <= bottom)
        .collect()
}

fn selected<T>(term: &Term<T>) -> Option<SelectionRange> {
    term.selection.as_ref().and_then(|s| s.to_range(term))
}

/// Where the matches start, oldest first, collected a few lines at a time.
#[derive(Default)]
struct Tally {
    /// Line counted from the oldest one of the history, and column.
    at: Vec<(usize, usize)>,
    next: usize,
    /// The newest one, when there are more than [`MOST`] and not all are kept.
    newest: Option<(usize, usize)>,
}

impl Tally {
    /// Reads at most about `lines` lines more. True when nothing is left to do.
    fn read<T>(&mut self, term: &Term<T>, regex: &mut RegexSearch, lines: usize) -> bool {
        let history = term.history_size();
        if self.next >= term.total_lines() {
            return true;
        }
        let first = Line(self.next as i32 - history as i32);
        let last = last_row(term, term.bottommost_line().min(first + (lines as i32 - 1)));
        for m in between(term, regex, first, last) {
            let at = place(history, *m.start());
            if self.at.len() == MOST {
                self.newest = Some(at);
            } else {
                self.at.push(at);
            }
        }
        self.next = (last.0 + history as i32) as usize + 1;
        self.next >= term.total_lines()
    }
}

fn place(history: usize, p: Point) -> (usize, usize) {
    ((p.line.0 + history as i32).max(0) as usize, p.column.0)
}

/// What is known of the matches of a query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Matches {
    /// Number of the selected one, from 1 for the oldest.
    pub current: Option<usize>,
    pub total: usize,
    /// There are more than [`MOST`].
    pub capped: bool,
    /// False until the first count has ended.
    pub counted: bool,
}

/// What the terminal reads to mark the matches.
pub(super) struct Marks {
    pub(super) regex: Mutex<RegexSearch>,
    /// Latest finished count, and how long it took.
    found: Mutex<Option<(Tally, Duration)>>,
}

/// Bytes received, screen in use, lines of history and columns.
type Content = (u64, bool, usize, usize);

/// A query under way. The matches are marked in the terminal for as long as it lives.
pub struct Search {
    term: Arc<FairMutex<Emulator>>,
    signals: Arc<Signals>,
    pub(super) marks: Arc<Marks>,
    /// Raised to stop the count under way.
    stop: Arc<AtomicBool>,
    /// What the terminal held when the last count began.
    seen: Content,
    begun: Instant,
    /// A step that waits for the count, forward or not.
    wanted: Option<bool>,
}

impl Search {
    /// `None` when there is nothing to look for.
    pub(super) fn new(
        term: Arc<FairMutex<Emulator>>,
        signals: Arc<Signals>,
        query: &str,
        match_case: bool,
    ) -> Option<Self> {
        let regex = Mutex::new(pattern(query, match_case)?);
        let mut search = Self {
            term,
            signals,
            marks: Arc::new(Marks { regex, found: Mutex::default() }),
            stop: Arc::default(),
            seen: Content::default(),
            begun: Instant::now(),
            wanted: None,
        };
        search.count();
        search.signals.touch();
        Some(search)
    }

    fn content(&self) -> Content {
        let term = self.term.lock();
        let alternate = term.mode().contains(TermMode::ALT_SCREEN);
        (self.signals.bytes.load(Ordering::Relaxed), alternate, term.history_size(), term.columns())
    }

    fn count(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::default();
        (self.seen, self.begun) = (self.content(), Instant::now());
        let mut regex = self.marks.regex.lock().clone();
        let (term, signals) = (self.term.clone(), self.signals.clone());
        let (marks, stop) = (self.marks.clone(), self.stop.clone());
        std::thread::spawn(move || {
            let begun = Instant::now();
            let mut tally = Tally::default();
            loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let done = tally.read(&term.lock(), &mut regex, SLICE);
                std::thread::sleep(GAP);
                if done {
                    break;
                }
            }
            *marks.found.lock() = Some((tally, begun.elapsed()));
            // Let go before the wake: the frame that follows must not find this count still running.
            drop(stop);
            signals.waker.wake(Duration::ZERO);
        });
    }

    /// Counts again when the terminal has printed since. Returns how long to wait for the next look when it
    /// is too early.
    pub fn refresh(&mut self) -> Option<Duration> {
        let took = self.marks.found.lock().as_ref().map(|(_, took)| *took);
        let counted = took.is_some();
        if counted && let Some(forward) = self.wanted.take() {
            self.step_listed(forward);
        }
        // The thread of a count holds its flag. A long one is left to end.
        if !counted || Arc::strong_count(&self.stop) > 1 || self.content() == self.seen {
            return None;
        }
        // A long history is counted less often, so that a printing program is not read all the time.
        let wait = RECOUNT.max(took.unwrap_or_default() * 10).saturating_sub(self.begun.elapsed());
        if !wait.is_zero() {
            return Some(wait);
        }
        self.count();
        None
    }

    pub fn matches(&self) -> Matches {
        let selected = {
            let term = self.term.lock();
            selected(&term).map(|r| place(term.history_size(), r.start))
        };
        let found = self.marks.found.lock();
        let Some((tally, _)) = found.as_ref() else { return Matches::default() };
        Matches {
            current: selected.and_then(|at| tally.at.binary_search(&at).ok()).map(|i| i + 1),
            total: tally.at.len(),
            capped: tally.newest.is_some(),
            counted: true,
        }
    }

    /// Selects the next match, or the one before, and brings it into view. Only the lines around are read
    /// here: a match farther away is taken from the count, by [`Self::refresh`] if it has not ended yet.
    pub fn step(&mut self, forward: bool) -> bool {
        self.wanted = None;
        if self.step_near(forward) {
            return true;
        }
        if self.marks.found.lock().is_some() {
            return self.step_listed(forward);
        }
        self.wanted = Some(forward);
        false
    }

    fn step_near(&self, forward: bool) -> bool {
        let mut term = self.term.lock();
        let current = selected(&term).map(|r| r.start);
        let from = current
            .map_or_else(|| if forward { term.topmost_line() } else { term.bottommost_line() }, |p| p.line);
        let reach = SLICE as i32;
        let (first, last) = if forward {
            (first_row(&term, from), last_row(&term, term.bottommost_line().min(from + reach)))
        } else {
            (first_row(&term, term.topmost_line().max(from - reach)), last_row(&term, from))
        };
        let regex = &mut self.marks.regex.lock();
        let mut all = between(&term, regex, first, last);
        let found = if forward {
            all.find(|m| current.is_none_or(|c| *m.start() > c))
        } else {
            all.take_while(|m| current.is_none_or(|c| *m.start() < c)).last()
        };
        found.is_some_and(|m| self.select(&mut term, m))
    }

    fn step_listed(&self, forward: bool) -> bool {
        let mut term = self.term.lock();
        let history = term.history_size();
        let current = selected(&term).map(|r| place(history, r.start));
        let next = self.marks.found.lock().as_ref().and_then(|(tally, _)| {
            let at = &tally.at;
            let beyond = current.and_then(|c| {
                if forward {
                    at.get(at.partition_point(|p| *p <= c))
                } else {
                    at.partition_point(|p| *p < c).checked_sub(1).map(|i| &at[i])
                }
            });
            // Round to the other end.
            let newest = tally.newest.as_ref().or(at.last());
            beyond.or(if forward { at.first() } else { newest }).copied()
        });
        let Some((line, column)) = next else { return false };
        let line = Line(line as i32 - history as i32);
        let line = line.max(term.topmost_line()).min(term.bottommost_line());
        let from = Point::new(line, Column(column));
        let last = last_row(&term, term.bottommost_line().min(line + SLICE as i32));
        let regex = &mut self.marks.regex.lock();
        let found = between(&term, regex, first_row(&term, line), last).find(|m| *m.start() >= from);
        found.is_some_and(|m| self.select(&mut term, m))
    }

    fn select(&self, term: &mut Emulator, found: Match) -> bool {
        let mut s = Selection::new(SelectionType::Simple, *found.start(), Side::Left);
        s.update(*found.end(), Side::Right);
        term.selection = Some(s);
        self.signals.moving(term, |t| t.scroll_to_point(*found.start()));
        self.signals.touch();
        true
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.signals.touch();
    }
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Scroll;
    use alacritty_terminal::index::{Column, Line, Point};
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    use super::*;
    use crate::terminal::GridSize;

    fn term(cols: u16, rows: u16, output: &str) -> Term<VoidListener> {
        let config = Config { scrolling_history: 20_000, ..Config::default() };
        let mut t = Term::new(config, &GridSize { cols, rows }, VoidListener);
        Processor::<StdSyncHandler>::new().advance(&mut t, output.as_bytes());
        t
    }

    fn count(t: &Term<VoidListener>, query: &str, match_case: bool) -> Tally {
        let mut tally = Tally::default();
        let mut regex = pattern(query, match_case).expect("a query");
        while !tally.read(t, &mut regex, 7) {}
        tally
    }

    fn point(line: i32, col: usize) -> Point {
        Point::new(Line(line), Column(col))
    }

    #[test]
    fn search_is_literal_and_case_is_optional() {
        let t = term(40, 5, "Ab.c ab.c abXc");
        assert_eq!(count(&t, "ab.c", false).at.len(), 2);
        assert_eq!(count(&t, "ab.c", true).at, [(0, 5)]);
        assert!(pattern("", false).is_none());
    }

    #[test]
    fn search_counts_every_line_once_across_slices() {
        let text: String = (0..100).map(|i| format!("line {i} word\r\n")).collect();
        let t = term(40, 5, &text);
        let tally = count(&t, "word", false);
        assert_eq!(tally.at.len(), 100);
        assert!(tally.at.windows(2).all(|w| w[0] < w[1]) && tally.newest.is_none());
    }

    #[test]
    fn search_count_stops_at_the_most() {
        let t = term(40, 5, &"x\r\n".repeat(MOST + 5));
        let tally = count(&t, "x", false);
        assert_eq!((tally.at.len(), tally.newest.is_some()), (MOST, true));
    }

    #[test]
    fn search_finds_words_across_wrapped_lines_and_wide_characters() {
        // "needle" starts at column 7 of a line of 10 and ends on the next one. Slices of 7 lines cut there.
        let t = term(10, 4, &format!("{}.......needle\r\n漢字 漢字", "a\r\n".repeat(6)));
        assert_eq!(count(&t, "needle", false).at, [(6, 7)]);
        assert_eq!(count(&t, "字", false).at.len(), 2);
    }

    #[test]
    fn search_marks_only_what_the_viewport_shows() {
        let mut t = term(20, 3, "key\r\n\r\n\r\n\r\n\r\nkey 漢字 key");
        let mut regex = pattern("key", false).unwrap();
        assert_eq!(in_view(&t, &mut regex), [point(2, 0)..=point(2, 2), point(2, 9)..=point(2, 11)]);
        t.scroll_display(Scroll::Top);
        assert_eq!(in_view(&t, &mut regex), [point(-3, 0)..=point(-3, 2)]);
    }

    #[test]
    fn search_in_the_alternate_screen_sees_only_that_screen() {
        let t = term(20, 3, "word\r\n\x1b[?1049h\x1b[Hother word");
        assert_eq!(count(&t, "word", false).at, [(0, 6)]);
    }
}
