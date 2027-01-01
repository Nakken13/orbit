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
    Terminal::spawn(&command(args), SIZE, 1000, Arc::new(Wakes::default()), |_| {}).unwrap()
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
    assert!(t.find("00000150 THE", true), "case-insensitive, in scrollback");
    assert_eq!(t.selected_text().as_deref(), Some("00000150 the"));
    assert!(!t.find("absent.*", true));
    t.select_all();
    let all = t.selected_text().unwrap();
    assert!(all.contains("00000000 the") && all.contains("flood done"));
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
