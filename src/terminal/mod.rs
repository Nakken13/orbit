//! Terminal emulator state fed by a PTY, independent from how (or whether) it is displayed.

pub mod input;
pub mod palette;
pub mod render;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::search::RegexSearch;
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use parking_lot::{FairMutex, Mutex};

use crate::pty::{Command, InputRejected, Pty, PtySink, PtyWriter};
use palette::Palette;

/// Bytes parsed per lock acquisition, so the UI never waits long for a busy terminal.
const PARSE_SLICE: usize = 16 * 1024;
const MAX_TITLE: usize = 160;
/// Largest clipboard write accepted from a terminal program (OSC 52).
const MAX_OSC52: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }
    fn screen_lines(&self) -> usize {
        self.rows as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

/// Lets PTY threads request a redraw without knowing about the UI.
pub trait Waker: Send + Sync + 'static {
    /// Redraw within `delay`.
    fn wake(&self, delay: Duration);
}

/// Repaint cadence the UI wants for a terminal. `NEVER` while it is off-screen.
pub const NEVER: u32 = u32::MAX;

struct Signals {
    /// Bumped whenever visible content may have changed.
    generation: AtomicU64,
    cadence_ms: AtomicU32,
    /// A wake-up is already scheduled; cleared when the UI reads the terminal.
    wake_pending: AtomicBool,
    last_output_ms: AtomicU64,
    bytes: AtomicU64,
    bell: AtomicBool,
    closed: AtomicBool,
    size: Mutex<GridSize>,
    title: Mutex<Option<String>>,
    clipboard: Mutex<Option<String>>,
    writer: Mutex<Option<PtyWriter>>,
    start: Instant,
    waker: Arc<dyn Waker>,
}

impl Signals {
    fn touch(&self) {
        self.generation.fetch_add(1, Ordering::Release);
        let cadence = self.cadence_ms.load(Ordering::Relaxed);
        if cadence != NEVER && !self.wake_pending.swap(true, Ordering::AcqRel) {
            self.waker.wake(Duration::from_millis(cadence.into()));
        }
    }
}

/// Receives emulator events. Runs with the terminal locked, so it must never lock it again.
#[derive(Clone)]
pub struct Listener(Arc<Signals>);

impl Listener {
    fn reply(&self, text: &str) {
        if let Some(w) = &*self.0.writer.lock() {
            w.write(text.as_bytes());
        }
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(text) => self.reply(&text),
            Event::Title(title) => {
                let clean: String = title
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_TITLE)
                    .collect();
                *self.0.title.lock() = Some(clean);
            }
            Event::ResetTitle => *self.0.title.lock() = None,
            Event::ClipboardStore(_, text) if text.len() <= MAX_OSC52 => {
                *self.0.clipboard.lock() = Some(text);
            }
            // Clipboard reads are never answered: a program must not see the user's clipboard.
            Event::ColorRequest(index, format) => {
                self.reply(&format(Palette::default().indexed_rgb(index)));
            }
            Event::TextAreaSizeRequest(format) => {
                let s = *self.0.size.lock();
                self.reply(&format(WindowSize {
                    num_lines: s.rows,
                    num_cols: s.cols,
                    cell_width: 8,
                    cell_height: 17,
                }));
            }
            Event::Bell => self.0.bell.store(true, Ordering::Relaxed),
            _ => {}
        }
    }
}

pub type Emulator = Term<Listener>;

struct Sink {
    term: Arc<FairMutex<Emulator>>,
    parser: Processor,
    signals: Arc<Signals>,
}

impl PtySink for Sink {
    fn output(&mut self, bytes: &[u8]) {
        for slice in bytes.chunks(PARSE_SLICE) {
            let mut term = self.term.lock();
            self.parser.advance(&mut *term, slice);
        }
        let s = &self.signals;
        s.bytes.fetch_add(bytes.len() as u64, Ordering::Relaxed);
        s.last_output_ms
            .store(s.start.elapsed().as_millis() as u64, Ordering::Relaxed);
        s.touch();
    }

    fn deadline(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    fn flush(&mut self) {
        if self.deadline().is_some() {
            self.parser.stop_sync(&mut *self.term.lock());
            self.signals.touch();
        }
    }

    fn closed(&mut self) {
        self.signals.closed.store(true, Ordering::Release);
        self.signals.touch();
    }
}

/// A live terminal: emulator state plus the process feeding it.
pub struct Terminal {
    term: Arc<FairMutex<Emulator>>,
    signals: Arc<Signals>,
    pty: Pty,
    search: Option<Search>,
}

struct Search {
    regex: RegexSearch,
    query: String,
}

impl Terminal {
    pub fn spawn(
        command: &Command,
        size: GridSize,
        scrollback: usize,
        waker: Arc<dyn Waker>,
        on_exit: impl FnOnce(u32) + Send + 'static,
    ) -> std::io::Result<Self> {
        let signals = Arc::new(Signals {
            generation: AtomicU64::new(1),
            cadence_ms: AtomicU32::new(NEVER),
            wake_pending: AtomicBool::new(false),
            last_output_ms: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            bell: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            size: Mutex::new(size),
            title: Mutex::new(None),
            clipboard: Mutex::new(None),
            writer: Mutex::new(None),
            start: Instant::now(),
            waker,
        });
        let config = Config {
            scrolling_history: scrollback,
            osc52: Osc52::OnlyCopy,
            ..Config::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(
            config,
            &size,
            Listener(signals.clone()),
        )));
        // Hold the emulator until the writer exists: ConPTY queries it immediately at startup.
        let guard = term.lock();
        let pty = Pty::spawn(
            command,
            size.cols,
            size.rows,
            Sink {
                term: term.clone(),
                parser: Processor::new(),
                signals: signals.clone(),
            },
            on_exit,
        )?;
        *signals.writer.lock() = Some(pty.writer());
        drop(guard);
        Ok(Self {
            term,
            signals,
            pty,
            search: None,
        })
    }

    pub fn pty(&self) -> &Pty {
        &self.pty
    }

    /// Runs `f` with the emulator locked.
    pub fn with<R>(&self, f: impl FnOnce(&mut Emulator) -> R) -> R {
        f(&mut self.term.lock())
    }

    /// Content version. Reading it re-arms the redraw request.
    pub fn generation(&self) -> u64 {
        self.signals.wake_pending.store(false, Ordering::Release);
        self.signals.generation.load(Ordering::Acquire)
    }

    /// How soon output should reach the screen, or [`NEVER`].
    pub fn set_cadence(&self, ms: u32) {
        if self.signals.cadence_ms.swap(ms, Ordering::Relaxed) == NEVER {
            self.signals.wake_pending.store(false, Ordering::Release);
        }
    }

    pub fn size(&self) -> GridSize {
        *self.signals.size.lock()
    }

    /// Changes the logical grid. Only explicit user resizing calls this, never camera zoom.
    pub fn resize(&self, size: GridSize) {
        let mut current = self.signals.size.lock();
        if *current == size {
            return;
        }
        *current = size;
        drop(current);
        self.term.lock().resize(size);
        self.pty.resize(size.cols, size.rows);
        self.signals.touch();
    }

    pub fn title(&self) -> Option<String> {
        self.signals.title.lock().clone()
    }

    pub fn take_clipboard(&self) -> Option<String> {
        self.signals.clipboard.lock().take()
    }

    pub fn take_bell(&self) -> bool {
        self.signals.bell.swap(false, Ordering::Relaxed)
    }

    pub fn output_closed(&self) -> bool {
        self.signals.closed.load(Ordering::Acquire)
    }

    pub fn bytes_received(&self) -> u64 {
        self.signals.bytes.load(Ordering::Relaxed)
    }

    /// Time since the last output, `None` before any.
    pub fn quiet_for(&self) -> Option<Duration> {
        let last = self.signals.last_output_ms.load(Ordering::Relaxed);
        (last > 0).then(|| {
            self.signals
                .start
                .elapsed()
                .saturating_sub(Duration::from_millis(last))
        })
    }

    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    /// Sends user input and returns the view to the live prompt.
    pub fn send(&self, bytes: &[u8]) -> Result<(), InputRejected> {
        self.pty.write(bytes)?;
        let mut term = self.term.lock();
        let moved = term.grid().display_offset() != 0 || term.selection.take().is_some();
        if moved {
            term.scroll_display(alacritty_terminal::grid::Scroll::Bottom);
            drop(term);
            self.signals.touch();
        }
        Ok(())
    }

    pub fn scroll(&self, lines: i32) {
        self.scroll_by(alacritty_terminal::grid::Scroll::Delta(lines));
    }

    pub fn scroll_by(&self, scroll: alacritty_terminal::grid::Scroll) {
        self.term.lock().scroll_display(scroll);
        self.signals.touch();
    }

    pub fn set_scrollback(&self, lines: usize) {
        self.term.lock().set_options(Config {
            scrolling_history: lines,
            osc52: Osc52::OnlyCopy,
            ..Config::default()
        });
        self.signals.touch();
    }

    pub fn start_selection(&self, kind: SelectionType, at: Point, side: Side) {
        self.term.lock().selection = Some(Selection::new(kind, at, side));
        self.signals.touch();
    }

    pub fn update_selection(&self, at: Point, side: Side) {
        if let Some(s) = &mut self.term.lock().selection {
            s.update(at, side);
        }
        self.signals.touch();
    }

    pub fn clear_selection(&self) {
        if self.term.lock().selection.take().is_some() {
            self.signals.touch();
        }
    }

    pub fn select_all(&self) {
        let mut term = self.term.lock();
        let (top, bottom, last) = (term.topmost_line(), term.bottommost_line(), term.last_column());
        let mut s = Selection::new(SelectionType::Simple, Point::new(top, Column(0)), Side::Left);
        s.update(Point::new(bottom, last), Side::Right);
        term.selection = Some(s);
        drop(term);
        self.signals.touch();
    }

    pub fn selected_text(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|s| !s.is_empty())
    }

    /// Finds the next occurrence of literal `query`, selects it and scrolls it into view.
    pub fn find(&mut self, query: &str, forward: bool) -> bool {
        if query.is_empty() {
            self.clear_selection();
            return false;
        }
        if self.search.as_ref().is_none_or(|s| s.query != query) {
            let Ok(regex) = RegexSearch::new(&format!("(?i){}", escape_regex(query))) else {
                return false;
            };
            self.search = Some(Search {
                regex,
                query: query.to_owned(),
            });
        }
        let regex = &mut self.search.as_mut().unwrap().regex;
        let mut term = self.term.lock();
        let current = term.selection.as_ref().and_then(|s| s.to_range(&term));
        let (origin, direction, side) = if forward {
            let start = current.map_or(Point::new(term.topmost_line(), Column(0)), |r| {
                next_point(&*term, r.end)
            });
            (start, Direction::Right, Side::Left)
        } else {
            let end = current.map_or(Point::new(term.bottommost_line(), term.last_column()), |r| {
                previous_point(&*term, r.start)
            });
            (end, Direction::Left, Side::Right)
        };
        let Some(found) = term.search_next(regex, origin, direction, side, None) else {
            return false;
        };
        let mut s = Selection::new(SelectionType::Simple, *found.start(), Side::Left);
        s.update(*found.end(), Side::Right);
        term.selection = Some(s);
        term.scroll_to_point(*found.start());
        drop(term);
        self.signals.touch();
        true
    }

    /// Visible screen as plain text. Used by tests and by copy actions.
    pub fn screen_text(&self) -> String {
        let term = self.term.lock();
        let end = Point::new(Line(term.screen_lines() as i32 - 1), term.last_column());
        term.bounds_to_string(Point::new(Line(0), Column(0)), end)
    }
}

fn next_point(term: &Emulator, p: Point) -> Point {
    if p.column < term.last_column() {
        Point::new(p.line, p.column + 1)
    } else if p.line < term.bottommost_line() {
        Point::new(p.line + 1, Column(0))
    } else {
        Point::new(term.topmost_line(), Column(0))
    }
}

fn previous_point(term: &Emulator, p: Point) -> Point {
    if p.column > Column(0) {
        Point::new(p.line, p.column - 1)
    } else if p.line > term.topmost_line() {
        Point::new(p.line - 1, term.last_column())
    } else {
        Point::new(term.bottommost_line(), term.last_column())
    }
}

fn escape_regex(s: &str) -> String {
    s.chars().fold(String::with_capacity(s.len()), |mut o, c| {
        if r"\.+*?()|[]{}^$#&-~/".contains(c) {
            o.push('\\');
        }
        o.push(c);
        o
    })
}
