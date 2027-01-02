//! End-to-end terminal tests against real pseudoconsoles running `orbit-fixture`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, NamedColor};
use orbit::pty::{Command, wait_for_exit};
use orbit::terminal::input::encode_paste;
use orbit::terminal::{GridSize, Terminal, Waker};

#[derive(Default)]
struct Wakes(AtomicU64);
impl Waker for Wakes {
    fn wake(&self, _: Duration) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

fn command(args: &[&str]) -> Command {
    Command {
        program: env!("CARGO_BIN_EXE_orbit-fixture").into(),
        args: args.iter().map(Into::into).collect(),
        ..Command::default()
    }
}

const SIZE: GridSize = GridSize { cols: 80, rows: 24 };

fn start(args: &[&str]) -> Terminal {
    start_with(args, 1000)
}

fn start_with(args: &[&str], history: usize) -> Terminal {
    Terminal::spawn(&command(args), SIZE, history, Arc::new(Wakes::default()), |_| {}).unwrap()
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_text(t: &Terminal, text: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    while !t.screen_text().contains(text) {
        assert!(Instant::now() < end, "no {text:?} in:\n{}", t.screen_text());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn renders_colors_cursor_movement_and_wide_glyphs() {
    let t = start(&["ansi"]);
    wait_text(&t, "ready");
    t.with(|term| {
        let grid = term.grid();
        let row = |l: i32| &grid[alacritty_terminal::index::Line(l)];
        let col = alacritty_terminal::index::Column;
        assert_eq!(row(0)[col(0)].fg, Color::Named(NamedColor::Red));
        assert!(matches!(row(0)[col(4)].fg, Color::Spec(c) if (c.r, c.g, c.b) == (10, 200, 30)));
        assert!(row(0)[col(4)].flags.contains(Flags::BOLD));
        assert_eq!(row(4)[col(9)].c, 'p');
        assert_eq!(row(6)[col(5)].c, '漢');
        assert!(row(6)[col(5)].flags.contains(Flags::WIDE_CHAR));
        assert!(row(6)[col(6)].flags.contains(Flags::WIDE_CHAR_SPACER));
    });
}

#[test]
fn alternate_screen_restores_primary_content() {
    let t = start(&["alt"]);
    wait_text(&t, "alternate");
    assert!(t.mode().contains(TermMode::ALT_SCREEN));
    assert!(!t.screen_text().contains("primary"));
    t.send(b"\r").unwrap();
    wait_text(&t, "restored");
    assert!(t.screen_text().contains("primary") && !t.mode().contains(TermMode::ALT_SCREEN));
}

#[test]
fn input_reaches_only_the_addressed_terminal() {
    let (a, b) = (start(&["echo", "A"]), start(&["echo", "B"]));
    wait_text(&a, "echo A ready");
    wait_text(&b, "echo B ready");
    a.send("only-é-漢\r".as_bytes()).unwrap();
    wait_text(&a, "[A] only-é-漢");
    b.send(b"second\r").unwrap();
    wait_text(&b, "[B] second");
    assert!(!b.screen_text().contains("only"));
    assert!(!a.screen_text().contains("second"));
}

#[test]
fn resize_reaches_the_program() {
    let t = start(&["size"]);
    wait_text(&t, "size 80x24");
    t.resize(GridSize { cols: 101, rows: 31 });
    wait_text(&t, "size 101x31");
}

#[test]
fn flood_is_complete_and_scrollback_stays_bounded() {
    let t = start(&["flood", "12000", "hold"]);
    wait_text(&t, "flood done");
    // The last lines are intact: backpressure slowed the program, nothing was dropped.
    assert!(t.screen_text().contains("00011999 the quick brown fox"));
    t.with(|term| assert_eq!(term.grid().history_size(), 1000));
}

#[test]
fn offscreen_terminals_do_not_request_frames() {
    let wakes = Arc::new(Wakes::default());
    let t = Terminal::spawn(&command(&["flood", "5000", "hold"]), SIZE, 500, wakes.clone(), |_| {}).unwrap();
    wait_text(&t, "flood done");
    assert_eq!(wakes.0.load(Ordering::Relaxed), 0);
    t.set_cadence(16);
    t.send(b"x").unwrap();
    until("a wake-up once visible", || wakes.0.load(Ordering::Relaxed) > 0);
}

#[test]
fn control_c_interrupts_and_exit_code_is_reported() {
    let code = Arc::new(AtomicU32::new(u32::MAX));
    let c = code.clone();
    let t = Terminal::spawn(&command(&["exit", "42"]), SIZE, 100, Arc::new(Wakes::default()), move |x| {
        c.store(x, Ordering::SeqCst);
    })
    .unwrap();
    until("exit code", || code.load(Ordering::SeqCst) == 42);
    until("output end", || t.output_closed());
    assert!(!t.pty().is_running());
    assert!(t.send(b"late").is_err(), "input to a finished process is refused");

    let t = start(&["tick", "50"]);
    wait_text(&t, "step 2");
    t.send(&[3]).unwrap();
    assert!(wait_for_exit(t.pty(), Duration::from_secs(10)));
}

#[test]
fn closing_terminates_only_this_terminal() {
    let (a, b) = (start(&["echo", "A"]), start(&["echo", "B"]));
    wait_text(&a, "ready");
    wait_text(&b, "ready");
    assert!(a.pty().owns_process(a.pty().pid()));
    assert!(!a.pty().owns_process(b.pty().pid()));
    assert!(!a.pty().owns_process(std::process::id()));
    a.pty().close(Duration::from_secs(5));
    assert!(wait_for_exit(a.pty(), Duration::from_secs(10)));
    b.send(b"alive\r").unwrap();
    wait_text(&b, "[B] alive");
}

#[test]
fn stubborn_processes_are_terminated_after_the_grace_period() {
    let t = start(&["stubborn"]);
    wait_text(&t, "stubborn ready");
    t.pty().close(Duration::from_millis(500));
    assert!(wait_for_exit(t.pty(), Duration::from_secs(8)));
}

#[test]
fn missing_folder_and_program_are_reported() {
    let mut c = command(&["exit"]);
    c.cwd = Some("Z:/definitely/missing".into());
    let e = Terminal::spawn(&c, SIZE, 100, Arc::new(Wakes::default()), |_| {}).err().unwrap();
    assert!(e.to_string().contains("Folder not found"));
    let c = Command { program: "no-such-program.exe".into(), ..Command::default() };
    assert!(Terminal::spawn(&c, SIZE, 100, Arc::new(Wakes::default()), |_| {}).is_err());
}

#[test]
fn vt_input_applications_receive_exact_bytes() {
    let t = start(&["raw"]);
    wait_text(&t, "raw ready");
    // Shift+Enter for Claude, an arrow key and a plain control byte.
    t.send(b"\x1b\r").unwrap();
    wait_text(&t, "<1b><0d>");
    t.send(b"\x1b[A").unwrap();
    wait_text(&t, "<1b><5b><41>");
    t.send(&[0x0a]).unwrap();
    wait_text(&t, "<0a>");
    t.send(&[0x03]).unwrap();
    wait_text(&t, "<03>");
}

/// The fixture writes what it gets to a file, so nothing depends on what the screen can hold.
#[test]
fn a_long_paste_arrives_exactly_once_inside_marks() {
    let dir = std::env::temp_dir().join(format!("orbit-paste-{}", orbit::platform::uuid_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = "{\"print\": \"\\u001b[?2004hready\"}\n{\"report\": \"input\"}";
    std::fs::write(dir.join("orbit-fixture.jsonl"), script).unwrap();
    let id = orbit::platform::uuid_v4();
    let c = Command { cwd: Some(dir.clone()), ..command(&["--session-id", &id]) };
    let t = Terminal::spawn(&c, SIZE, 1000, Arc::new(Wakes::default()), |_| {}).unwrap();
    until("the marks", || t.mode().contains(TermMode::BRACKETED_PASTE));
    let lines: Vec<String> = (1..=200).map(|i| format!("line {i} \u{1b}[201~ é 漢")).collect();
    t.send(&encode_paste(&lines.join("\r\n"), t.mode())).unwrap();
    let expected = format!("\u{1b}[200~{}\u{1b}[201~", lines.join("\r").replace("\u{1b}", ""));
    let input = || {
        let report = std::fs::read(dir.join(format!("input-{id}.json"))).ok()?;
        let report: serde_json::Value = serde_json::from_slice(&report).ok()?;
        Some(report["input"].as_str()?.to_owned())
    };
    until("the whole paste", || input().is_some_and(|i| i.len() >= expected.len()));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(input().unwrap(), expected);
    t.pty().close(Duration::from_millis(500));
    assert!(wait_for_exit(t.pty(), Duration::from_secs(8)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn selection_and_search() {
    let mut t = start(&["flood", "300", "hold"]);
    wait_text(&t, "flood done");
    let mut search = t.search("00000150 THE", false).unwrap();
    assert!(search.step(true), "case-insensitive, in scrollback");
    assert_eq!(t.selected_text().as_deref(), Some("00000150 the"));
    assert!(!t.search("00000150 THE", true).unwrap().step(true));
    assert!(!t.search("absent.*", false).unwrap().step(true));
    t.select_all();
    let all = t.selected_text().unwrap();
    assert!(all.contains("00000000 the") && all.contains("flood done"));
}

fn counted(search: &orbit::terminal::search::Search) -> orbit::terminal::search::Matches {
    until("the count", || search.matches().counted);
    search.matches()
}

#[test]
fn search_numbers_the_selected_match_among_all_of_them() {
    let mut t = start(&["flood", "300", "hold"]);
    wait_text(&t, "flood done");
    let mut search = t.search("quick", false).unwrap();
    let matches = counted(&search);
    assert_eq!((matches.total, matches.current, matches.capped), (300, None, false));
    search.step(true);
    assert_eq!(search.matches().current, Some(1));
    search.step(false);
    assert_eq!(search.matches().current, Some(300), "round to the newest one");
}

#[test]
fn search_counts_again_when_the_program_prints() {
    let mut t = start(&["tick", "50", "60"]);
    wait_text(&t, "step 2 ");
    let mut search = t.search("compiling", false).unwrap();
    let first = counted(&search).total;
    until("a new count", || {
        search.refresh();
        search.matches().total > first
    });
}

#[test]
fn search_of_ten_thousand_lines_leaves_the_terminal_to_the_window() {
    let mut t = start_with(&["flood", "10000", "hold"], 20_000);
    wait_text(&t, "flood done");
    let begun = Instant::now();
    let search = t.search("absent from every line", false).unwrap();
    let (mut worst, mut looks) = (Duration::ZERO, 0);
    loop {
        // What a frame of the window asks for.
        let look = Instant::now();
        t.with(|_| {});
        looks += 1;
        if search.matches().counted {
            break;
        }
        worst = worst.max(look.elapsed());
        std::thread::yield_now();
    }
    println!("count: {:?}, worst wait for the terminal: {worst:?} in {looks} looks", begun.elapsed());
    assert!(begun.elapsed() < Duration::from_secs(20));
    // The target is 4 ms. The limit here leaves room for a computer that runs other things.
    assert!(worst < Duration::from_millis(50), "{worst:?}");

    let mut dense = t.search("o", false).unwrap();
    let mut slowest = Duration::ZERO;
    for forward in [true, true, false, false, false] {
        let begun = Instant::now();
        dense.step(forward);
        dense.matches();
        t.with(|_| {});
        slowest = slowest.max(begun.elapsed());
    }
    println!("slowest step with a match in every line: {slowest:?}");
    assert!(slowest < Duration::from_millis(50), "{slowest:?}");
}

#[test]
fn search_for_a_far_match_does_not_read_the_history_during_the_step() {
    let mut t = start_with(&["flood", "20000", "hold"], 30_000);
    wait_text(&t, "flood done");
    // Backwards from the newest line, the only match is the whole history away.
    let mut search = t.search("00000005 the", false).unwrap();
    let begun = Instant::now();
    search.step(false);
    let took = begun.elapsed();
    assert!(took < Duration::from_millis(12), "{took:?}");
    until("the match", || {
        search.refresh();
        t.selected_text().as_deref() == Some("00000005 the")
    });
    assert!(!t.search("absent", false).unwrap().step(true));
}

/// Line number that the flood wrote at the start of the selected row.
fn selected_row(t: &Terminal) -> u32 {
    t.with(|term| {
        let line = term.selection.as_ref().unwrap().to_range(term).unwrap().start.line;
        let cells = &term.grid()[line];
        (0..8).map(|c| cells[alacritty_terminal::index::Column(c)].c).collect::<String>().parse().unwrap()
    })
}

#[test]
fn search_steps_between_matches_that_are_far_apart() {
    let mut t = start(&["flood", "700", "hold"]);
    wait_text(&t, "flood done");
    // Line 5, the lines 50 to 59, then, far below, the lines 500 to 599.
    let mut search = t.search("000005", false).unwrap();
    counted(&search);
    let mut walk = |forward, steps| {
        for _ in 0..steps {
            assert!(search.step(forward));
        }
        selected_row(&t)
    };
    assert_eq!(walk(true, 11), 59);
    assert_eq!([walk(true, 1), walk(true, 1)], [500, 501]);
    assert_eq!([walk(false, 1), walk(false, 1)], [500, 59]);
    assert_eq!([walk(false, 10), walk(false, 1)], [5, 599]);
}

#[test]
fn search_steps_over_adjacent_wide_characters_one_by_one() {
    let mut t = start(&["echo", "漢漢漢"]);
    wait_text(&t, "漢");
    let mut search = t.search("漢", false).unwrap();
    assert_eq!(counted(&search).total, 3);
    let order: Vec<_> = [true, true, true, true, false, false]
        .into_iter()
        .map(|forward| {
            search.step(forward);
            search.matches().current.unwrap()
        })
        .collect();
    assert_eq!(order, [1, 2, 3, 1, 3, 2]);
}

#[test]
fn search_counts_again_when_the_history_is_cleared() {
    let mut t = start(&["flood", "300", "hold"]);
    wait_text(&t, "flood done");
    let mut search = t.search("quick", false).unwrap();
    assert_eq!(counted(&search).total, 300);
    assert!(t.clear_history());
    until("a new count", || {
        search.refresh();
        search.matches().total < 300
    });
}

#[test]
fn output_that_was_seen_is_not_said_to_be_below() {
    let mut t = start(&["raw"]);
    wait_text(&t, "raw ready");
    // Written without `send`, so that the view is not brought down.
    t.pty().write(&[b'a'; 1000]).unwrap();
    until("a history", || t.with(|t| t.grid().history_size()) > 20);
    t.scroll(10);
    t.pty().write(b"b").unwrap();
    until("output below", || t.output_below());
    // A search brings the view to the bottom.
    let mut search = t.search("<62>", false).unwrap();
    until("the match", || {
        search.refresh();
        search.step(true) && t.with(|t| t.grid().display_offset()) == 0
    });
    t.scroll(10);
    assert!(!t.output_below());
}

#[test]
fn search_goes_round_to_the_newest_match_beyond_those_counted() {
    let mut t = start_with(&["flood", "1500", "hold"], 5000);
    wait_text(&t, "flood done");
    let mut search = t.search("quick", false).unwrap();
    assert!(counted(&search).capped);
    search.step(true);
    assert_eq!(selected_row(&t), 0);
    search.step(false);
    assert_eq!(selected_row(&t), 1499);
}

#[test]
fn reading_position_stays_while_output_arrives_and_says_so() {
    let t = start(&["tick", "20", "60"]);
    wait_text(&t, "step 40 ");
    assert!(!t.output_below());
    t.scroll(10);
    let top = |t: &Terminal| {
        t.with(|term| {
            let line = alacritty_terminal::index::Line(-(term.grid().display_offset() as i32));
            let last = alacritty_terminal::index::Column(term.columns() - 1);
            let from = alacritty_terminal::index::Point::new(line, alacritty_terminal::index::Column(0));
            term.bounds_to_string(from, alacritty_terminal::index::Point::new(line, last))
        })
    };
    let read = top(&t);
    until("output below", || t.output_below());
    let seen = t.bytes_received();
    until("more output", || t.bytes_received() > seen + 200);
    assert_eq!(top(&t), read);
    t.scroll_by(alacritty_terminal::grid::Scroll::Bottom);
    assert!(!t.output_below());
}

#[test]
fn clearing_the_history_keeps_the_screen() {
    let t = start(&["flood", "300", "hold"]);
    wait_text(&t, "flood done");
    t.scroll(50);
    let history = |t: &Terminal| t.with(|t| t.grid().history_size());
    assert!(history(&t) > 200);
    assert!(t.clear_history());
    assert_eq!((history(&t), t.with(|t| t.grid().display_offset())), (0, 0));
    assert!(t.screen_text().contains("flood done"));

    let alternate = start(&["alt"]);
    wait_text(&alternate, "alternate");
    assert!(!alternate.clear_history());
}

#[test]
fn powershell_is_interactive() {
    let c = Command {
        program: r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe".into(),
        args: vec!["-NoLogo".into(), "-NoProfile".into()],
        ..Command::default()
    };
    let t = Terminal::spawn(&c, SIZE, 1000, Arc::new(Wakes::default()), |_| {}).unwrap();
    wait_text(&t, "PS ");
    t.send(b"'or' + 'bit'\r").unwrap();
    wait_text(&t, "\norbit");
}
