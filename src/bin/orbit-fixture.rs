//! Deterministic terminal program for tests, benchmarks and screenshots. Never contacts Claude.
//!
//! `orbit-fixture <mode> [args]`
//!
//! With `--session-id` or `--resume` it stands in for the Claude CLI and runs the hooks of
//! `--settings`, so the whole attention pipeline is exercised without any model. Three variables:
//!
//! - `ORBIT_FIXTURE_SCENE`: shows one still screen and sends its hooks once.
//! - `ORBIT_FIXTURE_SCRIPT`: plays a story instead. Name of a script in [`built_in`], or a file. Without
//!   it, a file `orbit-fixture.jsonl` in the folder where the program starts is played.
//! - `ORBIT_FIXTURE_HOME`: folder that remembers conversations. With it, `--resume` refuses an
//!   unknown identifier and lists the known ones when it has none, and `--session-id` refuses a used
//!   one. As in the real program, a conversation exists from its first prompt. Without it, every
//!   identifier is accepted and `--resume` needs one.
//!
//! Set them in the environment of the session, as `examples/gallery.rs` does: Orbit removes the
//! `ORBIT_*` variables it inherited itself.
//!
//! # Scripts
//!
//! One JSON object per line. Empty lines and lines starting with `#` are skipped. The whole script is
//! checked before it starts: a mistake prints its line and exits with code 2.
//!
//! | Line | Effect |
//! |---|---|
//! | `{"print": "text"}` | Writes the text. Escape sequences use `\u001b`, new lines `\r\n` |
//! | `{"wait": 200}` | Waits this many milliseconds |
//! | `{"hook": "Stop", ...}` | Runs the hook of this event and waits for it. Other fields go to the payload. `session_id` is added, and `source` for `SessionStart`, unless given. An event absent from the settings runs nothing, so check its spelling |
//! | `{"hold": "a", "hook": "Stop", ...}` | The event happens now but is not delivered yet |
//! | `{"send": "a"}` | Delivers a held event with its original time. Twice makes a duplicate |
//! | `{"key": {"1": "yes", "\u001b": "no"}}` | Waits for one of these keys, then goes to its label. One character or escape sequence each; Ctrl+C is `\u0003`. `any` takes every other key; without it they are ignored. Keys typed ahead are kept |
//! | `{"label": "yes"}` | A place to go to. A resumed conversation starts at `resumed` when it exists |
//! | `{"goto": "yes"}` | Goes to a label |
//! | `{"exit": 1}` | Ends the program with this code, without any hook |
//! | `{"report": "name"}` | Writes `name-<session id>.json` in the folder it started in, with its `args` and the `input` it gets, and goes on reading |
//!
//! `orbit-hook` gives up after 0.7 s, so a stalled computer loses events. The script then prints that the
//! event "may be lost": a test that sees it should play again instead of trusting the states.
//!
//! After its last line the program stays open and idle, like a session at its prompt. Held events go
//! straight to Orbit's pipe, because `orbit-hook` reads the clock itself; all others go through it.

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use orbit::claude::bridge::{Destination, HookEvent, LIFETIME, reduce};
use orbit::platform::{filetime_now, is_uuid};
use serde_json::{Map, Value, json};
use windows_sys::Win32::System::Console::*;

// The processes of `family` are meant to outlive what starts them.
#[allow(clippy::zombie_processes)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or_default();
    let number = |i: usize, default: u64| arg(i).parse().unwrap_or(default);
    // SAFETY: plain console configuration calls.
    unsafe {
        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0;
        GetConsoleMode(out, &mut mode);
        SetConsoleMode(out, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING | DISABLE_NEWLINE_AUTO_RETURN);
    }
    if args.iter().any(|a| a == "--version") {
        println!("2.1.356 (fixture)");
        return;
    }
    if args.iter().any(|a| a == "--session-id" || a == "--resume") {
        return fake_claude(&args);
    }
    let mut out = std::io::stdout().lock();
    match arg(0) {
        // Prints known sequences, then waits for one line.
        "ansi" => {
            write!(out, "\x1b[31mred\x1b[0m \x1b[1;38;2;10;200;30mtrue\x1b[0m\r\n").unwrap();
            write!(out, "\x1b[5;10Hplaced\x1b[7;1Hwide:漢字 emoji:🚀 é\r\nready\r\n").unwrap();
            out.flush().unwrap();
            wait_line();
        }
        // Enters the alternate screen, leaves it when a line arrives.
        "alt" => {
            write!(out, "primary\r\n\x1b[?1049h\x1b[2J\x1b[Halternate").unwrap();
            out.flush().unwrap();
            wait_line();
            write!(out, "\x1b[?1049lrestored\r\n").unwrap();
            out.flush().unwrap();
            wait_line();
        }
        // Echoes each line with a tag, proving which terminal received it.
        "echo" => {
            let tag = arg(1);
            writeln!(out, "echo {tag} ready").unwrap();
            out.flush().unwrap();
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if line.trim() == "exit" {
                    std::process::exit(7);
                }
                writeln!(out, "[{tag}] {line}").unwrap();
                out.flush().unwrap();
            }
        }
        // Prints raw input bytes in hex, as a VT application such as Claude Code receives them.
        "raw" => {
            raw_input();
            write!(out, "raw ready\r\n").unwrap();
            out.flush().unwrap();
            let mut buf = [0u8; 64];
            while let Ok(n @ 1..) = std::io::stdin().lock().read(&mut buf) {
                for b in &buf[..n] {
                    write!(out, "<{b:02x}>").unwrap();
                }
                out.flush().unwrap();
                if buf[..n].contains(&b'q') {
                    break;
                }
            }
        }
        // Reports the console size every time it changes.
        "size" => {
            let mut last = (0, 0);
            let end = Instant::now() + Duration::from_secs(number(1, 20));
            while Instant::now() < end {
                let size = console_size();
                if size != last {
                    last = size;
                    write!(out, "size {}x{}\r\n", size.0, size.1).unwrap();
                    out.flush().unwrap();
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        // High-volume output: <lines>, 0 = forever.
        "flood" => {
            // Batch like real high-volume programs do, instead of one console call per line.
            let mut out = std::io::BufWriter::with_capacity(16 * 1024, &mut out);
            let lines = number(1, 100_000);
            let mut i = 0u64;
            while lines == 0 || i < lines {
                write!(
                    out,
                    "\x1b[3{}m{i:08}\x1b[0m the quick brown fox jumps over the lazy dog 0123456789 abcdefghijklmnop\r\n",
                    1 + i % 6
                )
                .unwrap();
                i += 1;
            }
            write!(out, "flood done\r\n").unwrap();
            out.flush().unwrap();
            drop(out);
            if arg(2) == "hold" {
                wait_line();
            }
        }
        // Periodic modest output, like an agent at work: <interval ms> <seconds>.
        "tick" => {
            let end = Instant::now() + Duration::from_secs(number(2, 3600));
            let mut i = 0;
            while Instant::now() < end {
                write!(out, "\x1b[90mstep {i}\x1b[0m compiling module_{i}\r\n").unwrap();
                out.flush().unwrap();
                i += 1;
                std::thread::sleep(Duration::from_millis(number(1, 250)));
            }
        }
        // Three processes below this one: two children, and one whose parent ends.
        "family" => {
            let sleeper = || {
                let mut c = std::process::Command::new(std::env::current_exe().unwrap());
                c.args(["sleep", "600"]);
                c
            };
            for _ in 0..2 {
                writeln!(out, "child {}", sleeper().spawn().unwrap().id()).unwrap();
            }
            out.flush().unwrap();
            let mut parent = std::process::Command::new(std::env::current_exe().unwrap());
            parent.arg("orphan").status().unwrap();
            writeln!(out, "family ready").unwrap();
            out.flush().unwrap();
            std::thread::sleep(Duration::from_secs(600));
        }
        // Starts a process and ends, which leaves it without a parent.
        "orphan" => {
            let mut c = std::process::Command::new(std::env::current_exe().unwrap());
            let child = c.args(["sleep", "600"]).spawn().unwrap();
            writeln!(out, "child {}", child.id()).unwrap();
            out.flush().unwrap();
        }
        "exit" => std::process::exit(number(1, 0) as i32),
        "sleep" => std::thread::sleep(Duration::from_secs(number(1, 3600))),
        // Ignores the console close event, to exercise forced termination.
        "stubborn" => {
            unsafe extern "system" fn ignore(_: u32) -> i32 {
                std::thread::sleep(Duration::from_secs(60));
                1
            }
            // SAFETY: the handler has the required signature.
            unsafe { SetConsoleCtrlHandler(Some(ignore), 1) };
            writeln!(out, "stubborn ready").unwrap();
            out.flush().unwrap();
            std::thread::sleep(Duration::from_secs(60));
        }
        // Replays a scripted agent screen for screenshots: <name>.
        "scene" => {
            write!(out, "{}", scene(arg(1))).unwrap();
            out.flush().unwrap();
            std::thread::sleep(Duration::from_secs(36_000));
        }
        other => {
            eprintln!("unknown fixture mode: {other}");
            std::process::exit(2);
        }
    }
}

fn fail(code: i32, message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(code)
}

/// Script of every session that starts in its folder.
const FOLDER_SCRIPT: &str = "orbit-fixture.jsonl";

/// Stands in for the Claude CLI. See the top of this file.
fn fake_claude(args: &[String]) {
    let here = || Some(FOLDER_SCRIPT.to_owned()).filter(|f| std::path::Path::new(f).is_file());
    let script = std::env::var("ORBIT_FIXTURE_SCRIPT")
        .ok()
        .or_else(here)
        .map(|name| Script::load(&name).unwrap_or_else(|e| fail(2, &format!("script {name}: {e}"))));
    if script.is_some() {
        raw_input();
    }
    let mut keys = Keys::default();
    let session = Session::open(args, &mut keys);
    match script {
        Some(script) => script.play(&session, &mut keys),
        None => show_scene(&session),
    }
    std::thread::sleep(Duration::from_secs(36_000));
}

fn show_scene(session: &Session) {
    let name = std::env::var("ORBIT_FIXTURE_SCENE").unwrap_or_default();
    // The real program asks for marks around pasted text too.
    print("\x1b[?2004h");
    print(&scene(&name));
    let fire = |event: &str, fields: Value| {
        session.hook(event, fields.as_object().unwrap_or(&Map::new()));
    };
    fire("SessionStart", json!({}));
    if name != "ready" {
        fire("UserPromptSubmit", json!({}));
    }
    match name.as_str() {
        "permission" => fire("PermissionRequest", json!({ "tool_name": "Bash" })),
        "question" => fire("PreToolUse", json!({ "tool_name": "AskUserQuestion", "tool_use_id": "q1" })),
        "editing" => fire("PreToolUse", json!({ "tool_name": "Edit", "tool_use_id": "e1" })),
        "done" => fire("Stop", json!({})),
        "limit" => fire("StopFailure", json!({ "error": "rate_limit" })),
        "error" => fire("StopFailure", json!({ "error": "authentication_failed" })),
        _ => {}
    }
}

fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}

/// The conversation this process stands for.
struct Session {
    id: String,
    source: &'static str,
    settings: Value,
    home: Option<PathBuf>,
}

impl Session {
    /// Ends the program with the message of the real one when the identifier cannot be used.
    fn open(args: &[String], keys: &mut Keys) -> Self {
        let position = |flag: &str| args.iter().position(|a| a == flag);
        let value = |flag: &str| {
            position(flag).and_then(|i| args.get(i + 1)).filter(|v| !v.starts_with("--")).cloned()
        };
        let home = std::env::var_os("ORBIT_FIXTURE_HOME").map(PathBuf::from);
        let known = |id: &str| home.as_ref().map(|h| h.join(id).exists());
        let (id, source) = if position("--resume").is_some() {
            let id = value("--resume").unwrap_or_else(|| pick(home.as_ref(), keys));
            if known(&id) == Some(false) {
                fail(1, &format!("No conversation found with session ID: {id}"));
            }
            (id, "resume")
        } else {
            let id = value("--session-id").unwrap_or_default();
            if !is_uuid(&id) {
                fail(1, "Error: Invalid session ID. Must be a valid UUID.");
            }
            if known(&id) == Some(true) {
                // Neither the refusal nor its text is documented.
                fail(1, &format!("Error: Session ID {id} is already in use."));
            }
            (id, "startup")
        };
        let settings = value("--settings")
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self { id, source, settings, home }
    }

    /// The payload of an event that happens now. A first prompt makes its conversation exist.
    fn payload(&self, event: &str, fields: &Map<String, Value>) -> String {
        let mut payload = Map::new();
        payload.insert("session_id".into(), json!(self.id));
        payload.insert("hook_event_name".into(), json!(event));
        if event == "SessionStart" {
            payload.insert("source".into(), json!(self.source));
        }
        payload.extend(fields.clone());
        if event == "UserPromptSubmit"
            && let Some(home) = &self.home
            && let Some(id) = payload["session_id"].as_str().filter(|id| is_uuid(id))
        {
            let _ = std::fs::create_dir_all(home).and_then(|()| std::fs::write(home.join(id), ""));
        }
        Value::Object(payload).to_string()
    }

    /// Runs the hook the way the real program does, waits for it and returns how long it took.
    fn hook(&self, event: &str, fields: &Map<String, Value>) -> Duration {
        let start = Instant::now();
        let payload = self.payload(event, fields);
        let Some(command) = self.settings["hooks"][event][0]["hooks"][0]["command"].as_str() else {
            return Duration::ZERO;
        };
        let child = std::process::Command::new(command).stdin(std::process::Stdio::piped()).spawn();
        if let Ok(mut c) = child {
            let _ = c.stdin.take().map(|mut i| i.write_all(payload.as_bytes()));
            let _ = c.wait();
        }
        start.elapsed()
    }

    /// The event as `orbit-hook` would report it now.
    fn event(&self, event: &str, fields: &Map<String, Value>) -> HookEvent {
        let reduced = reduce(self.payload(event, fields).as_bytes()).unwrap_or_default();
        HookEvent { at: filetime_now(), ..reduced }
    }
}

/// The conversation picker: a digit chooses.
fn pick(home: Option<&PathBuf>, keys: &mut Keys) -> String {
    let Some(home) = home else { fail(2, "--resume without an identifier needs ORBIT_FIXTURE_HOME") };
    raw_input();
    let files = std::fs::read_dir(home).into_iter().flatten().flatten();
    let mut ids: Vec<String> =
        files.filter_map(|f| f.file_name().into_string().ok()).filter(|n| is_uuid(n)).collect();
    ids.sort();
    print("Resume a conversation\r\n");
    for (i, id) in ids.iter().enumerate() {
        print(&format!("  {}. {id}\r\n", i + 1));
    }
    loop {
        let choice = keys.next().parse::<usize>().ok().and_then(|n| ids.get(n.checked_sub(1)?));
        if let Some(id) = choice {
            return id.clone();
        }
    }
}

/// Keys as a VT application receives them. Waiting blocks and costs nothing.
#[derive(Default)]
struct Keys {
    typed: Vec<u8>,
}

impl Keys {
    /// Ends the program when its input is closed.
    fn next(&mut self) -> String {
        loop {
            if let Some(length) = key_length(&self.typed) {
                let key: Vec<u8> = self.typed.drain(..length).collect();
                return String::from_utf8_lossy(&key).into_owned();
            }
            // Large, because an escape sequence cut in two would start with a false Escape.
            let mut chunk = [0u8; 8192];
            match std::io::stdin().lock().read(&mut chunk) {
                Ok(n @ 1..) => self.typed.extend(&chunk[..n]),
                _ => fail(1, "input closed"),
            }
        }
    }
}

/// Length of the first key: one character, or a whole escape sequence such as an arrow. `None` when
/// more bytes are needed.
fn key_length(typed: &[u8]) -> Option<usize> {
    let length = match typed {
        [] => return None,
        [0x1b, b'[' | b'O', rest @ ..] => 3 + rest.iter().position(|b| (0x40..=0x7e).contains(b))?,
        [first, ..] => (first.leading_ones() as usize).max(1),
    };
    (typed.len() >= length).then_some(length)
}

enum Step {
    Label(String),
    Print(String),
    Wait(Duration),
    Hook { event: String, fields: Map<String, Value>, hold: Option<String> },
    Send(String),
    Key(HashMap<String, String>),
    Goto(String),
    Exit(i32),
    Report(String),
}

struct Script {
    steps: Vec<Step>,
    labels: HashMap<String, usize>,
}

impl Script {
    fn load(name: &str) -> Result<Self, String> {
        match built_in(name) {
            Some(text) => Self::parse(text),
            None => Self::parse(&std::fs::read_to_string(name).map_err(|e| e.to_string())?),
        }
    }

    fn parse(text: &str) -> Result<Self, String> {
        let mut script = Self { steps: Vec::new(), labels: HashMap::new() };
        let mut held = Vec::new();
        // Labels may be defined after their use.
        let mut wanted = Vec::new();
        for (number, line) in (1..).zip(text.lines().map(str::trim)) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let step = parse_line(line).map_err(|e| format!("line {number}: {e}"))?;
            match &step {
                Step::Label(name) => {
                    if script.labels.insert(name.clone(), script.steps.len()).is_some() {
                        return Err(format!("line {number}: label {name:?} exists already"));
                    }
                }
                Step::Goto(label) => wanted.push((number, label.clone())),
                Step::Key(targets) => wanted.extend(targets.values().map(|t| (number, t.clone()))),
                Step::Hook { hold: Some(name), .. } => held.push(name.clone()),
                Step::Send(name) if !held.contains(name) => {
                    return Err(format!("line {number}: nothing held as {name:?}"));
                }
                _ => {}
            }
            script.steps.push(step);
        }
        match wanted.iter().find(|(_, label)| !script.labels.contains_key(label)) {
            Some((number, label)) => Err(format!("line {number}: no label {label:?}")),
            None => Ok(script),
        }
    }

    fn play(&self, session: &Session, keys: &mut Keys) {
        let orbit = Destination::from_env();
        let mut held: HashMap<&str, HookEvent> = HashMap::new();
        let resumed = self.labels.get("resumed").filter(|_| session.source == "resume");
        let mut next = resumed.copied().unwrap_or(0);
        while let Some(step) = self.steps.get(next) {
            next += 1;
            match step {
                Step::Label(_) => {}
                Step::Print(text) => print(text),
                Step::Report(name) => report(name, &session.id),
                Step::Wait(time) => std::thread::sleep(*time),
                Step::Hook { event, fields, hold: None } => {
                    let time = session.hook(event, fields);
                    if time >= LIFETIME {
                        report_lost(event, time);
                    }
                }
                Step::Hook { event, fields, hold: Some(name) } => {
                    held.insert(name, session.event(event, fields));
                }
                Step::Send(name) => {
                    if let (Some(orbit), Some(event)) = (&orbit, held.get(name.as_str())) {
                        let start = Instant::now();
                        if orbit.send(event.clone()).is_none() {
                            report_lost(&event.event, start.elapsed());
                        }
                    }
                }
                Step::Key(targets) => {
                    let label = loop {
                        let key = keys.next();
                        if let Some(label) = targets.get(&key).or_else(|| targets.get("any")) {
                            break label;
                        }
                    };
                    next = self.labels[label];
                }
                Step::Goto(label) => next = self.labels[label],
                Step::Exit(code) => std::process::exit(*code),
            }
        }
    }
}

/// Never comes back. The file is there before anything is read, and complete whenever it is.
fn report(name: &str, id: &str) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut input = Vec::new();
    loop {
        let text = json!({ "args": args, "input": String::from_utf8_lossy(&input) }).to_string();
        let (new, file) = (format!("{id}.new"), format!("{name}-{id}.json"));
        if std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, file)).is_err() {
            fail(2, "the report could not be written");
        }
        let mut chunk = [0u8; 8192];
        match std::io::stdin().lock().read(&mut chunk) {
            Ok(n @ 1..) => input.extend(&chunk[..n]),
            _ => fail(1, "input closed"),
        }
    }
}

fn report_lost(event: &str, time: Duration) {
    print(&format!("\r\nhook {event} took {} ms: its event may be lost\r\n", time.as_millis()));
}

fn parse_line(line: &str) -> Result<Step, String> {
    let mut fields: Map<String, Value> = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let text = |v: Value| v.as_str().map(str::to_owned).ok_or("expected a text");
    if let Some(event) = fields.remove("hook") {
        let hold = fields.remove("hold").map(text).transpose()?;
        return Ok(Step::Hook { event: text(event)?, fields, hold });
    }
    let mut entries = fields.into_iter();
    let (Some((verb, value)), None) = (entries.next(), entries.next()) else {
        return Err("expected one instruction".into());
    };
    Ok(match verb.as_str() {
        "label" => Step::Label(text(value)?),
        "print" => Step::Print(text(value)?),
        "wait" => Step::Wait(Duration::from_millis(value.as_u64().ok_or("expected milliseconds")?)),
        "send" => Step::Send(text(value)?),
        "goto" => Step::Goto(text(value)?),
        "report" => Step::Report(text(value)?),
        "key" => {
            let targets: HashMap<String, String> =
                serde_json::from_value(value).map_err(|e| e.to_string())?;
            let single = |k: &str| k == "any" || key_length(k.as_bytes()) == Some(k.len());
            if let Some(key) = targets.keys().find(|k| !single(k)) {
                return Err(format!("{key:?} is not one key"));
            }
            Step::Key(targets)
        }
        "exit" => {
            Step::Exit(value.as_i64().and_then(|c| i32::try_from(c).ok()).ok_or("expected an exit code")?)
        }
        other => return Err(format!("unknown instruction {other:?}")),
    })
}

/// Stories shared by tests. Those with a dialog take the digits, Enter and Escape of the real one.
fn built_in(name: &str) -> Option<&'static str> {
    Some(match name {
        // 1 or 2 approve, 3 refuses with a comment and the turn goes on, Escape refuses and stops it.
        "permission" => {
            r#"
            {"hook": "SessionStart"}
            {"hook": "UserPromptSubmit"}
            {"hook": "PreToolUse", "tool_name": "Bash", "tool_use_id": "1"}
            {"print": "Bash command\r\n  npm test\r\n1. Yes  2. Yes, and don't ask again  3. No\r\n"}
            {"hook": "PermissionRequest", "tool_name": "Bash"}
            {"key": {"1": "yes", "2": "yes", "\r": "yes", "3": "no", "\u001b": "stop"}}
            {"label": "yes"}
            {"hook": "PostToolUse", "tool_name": "Bash", "tool_use_id": "1"}
            {"label": "no"}
            {"hook": "PostToolBatch"}
            {"hook": "Stop"}
            {"goto": "end"}
            {"label": "stop"}
            {"hook": "Interrupt", "reason": "permission_denied"}
            {"label": "end"}
            {"print": "\r\n❯ \r\n? for shortcuts"}
            "#
        }
        "question" => {
            r#"
            {"hook": "SessionStart"}
            {"hook": "UserPromptSubmit"}
            {"print": "Which cache strategy?\r\n1. Fast reads  2. Always fresh\r\n"}
            {"hook": "PreToolUse", "tool_name": "AskUserQuestion", "tool_use_id": "1"}
            {"hook": "PermissionRequest", "tool_name": "AskUserQuestion"}
            {"key": {"1": "answered", "2": "answered", "\r": "answered", "\u001b": "stop"}}
            {"label": "answered"}
            {"hook": "PostToolUse", "tool_name": "AskUserQuestion", "tool_use_id": "1"}
            {"hook": "PostToolBatch"}
            {"hook": "Stop"}
            {"goto": "end"}
            {"label": "stop"}
            {"hook": "Interrupt", "reason": "permission_denied"}
            {"label": "end"}
            {"print": "\r\n❯ \r\n? for shortcuts"}
            "#
        }
        // Two requests open at once, approved one after the other.
        "parallel" => {
            r#"
            {"hook": "SessionStart"}
            {"hook": "UserPromptSubmit"}
            {"hook": "PreToolUse", "tool_name": "Bash", "tool_use_id": "1"}
            {"hook": "PermissionRequest", "tool_name": "Bash"}
            {"hook": "PreToolUse", "tool_name": "Edit", "tool_use_id": "2"}
            {"hook": "PermissionRequest", "tool_name": "Edit"}
            {"print": "Bash command\r\n1. Yes\r\n"}
            {"key": {"1": "first", "\r": "first"}}
            {"label": "first"}
            {"hook": "PostToolUse", "tool_name": "Bash", "tool_use_id": "1"}
            {"print": "Edit file\r\n1. Yes\r\n"}
            {"key": {"1": "second", "\r": "second"}}
            {"label": "second"}
            {"hook": "PostToolUse", "tool_name": "Edit", "tool_use_id": "2"}
            {"hook": "PostToolBatch"}
            {"hook": "Stop"}
            {"print": "\r\n❯ \r\n? for shortcuts"}
            "#
        }
        // One subagent asks for a permission. The other outlives the main turn, then wakes the session.
        "subagents" => {
            r#"
            {"hook": "SessionStart"}
            {"hook": "UserPromptSubmit"}
            {"hook": "SubagentStart", "agent_id": "a"}
            {"hook": "SubagentStart", "agent_id": "b"}
            {"hook": "PreToolUse", "agent_id": "a", "tool_name": "Bash", "tool_use_id": "1"}
            {"hook": "PermissionRequest", "agent_id": "a", "tool_name": "Bash"}
            {"print": "Bash command, from a subagent\r\n1. Yes\r\n"}
            {"key": {"1": "yes", "\r": "yes"}}
            {"label": "yes"}
            {"hook": "PostToolUse", "agent_id": "a", "tool_name": "Bash", "tool_use_id": "1"}
            {"hook": "SubagentStop", "agent_id": "a"}
            {"hook": "Stop", "background_tasks": [{"type": "subagent"}]}
            {"hook": "SubagentStop", "agent_id": "b"}
            {"hook": "UserPromptSubmit"}
            {"hook": "Stop"}
            {"print": "\r\n❯ \r\n? for shortcuts"}
            "#
        }
        // One call of each kind with a known duration, with the text and paths that must stay in the hook.
        "activity" => {
            r#"
            {"hook": "SessionStart", "model": "claude-opus-5-6"}
            {"hook": "UserPromptSubmit", "prompt": "secret"}
            {"hook": "PreToolUse", "tool_name": "Read", "tool_use_id": "1", "tool_input": {"file_path": "C:/secret"}, "model": "claude-opus-5-6", "effort": {"level": "high"}}
            {"wait": 100}
            {"hook": "PostToolUse", "tool_name": "Read", "tool_use_id": "1", "tool_response": "secret"}
            {"hook": "PreToolUse", "tool_name": "Grep", "tool_use_id": "2", "tool_input": {"pattern": "secret"}}
            {"wait": 50}
            {"hook": "PostToolUse", "tool_name": "Grep", "tool_use_id": "2"}
            {"hook": "PreToolUse", "tool_name": "Edit", "tool_use_id": "3"}
            {"wait": 50}
            {"hook": "PostToolUse", "tool_name": "Edit", "tool_use_id": "3"}
            {"hook": "PostToolBatch"}
            {"hook": "PreToolUse", "tool_name": "Agent", "tool_use_id": "4"}
            {"hook": "SubagentStart", "agent_id": "a"}
            {"hook": "PreToolUse", "agent_id": "a", "tool_name": "Bash", "tool_use_id": "5", "model": "claude-haiku-5-5", "effort": {"level": "low"}}
            {"wait": 50}
            {"hook": "PostToolUse", "agent_id": "a", "tool_name": "Bash", "tool_use_id": "5"}
            {"hook": "SubagentStop", "agent_id": "a"}
            {"hook": "PostToolUse", "tool_name": "Agent", "tool_use_id": "4"}
            {"hook": "PreToolUse", "tool_name": "Bash", "tool_use_id": "6", "tool_input": {"command": "secret"}}
            {"wait": 300}
            {"hook": "PostToolUse", "tool_name": "Bash", "tool_use_id": "6"}
            {"hook": "PostToolBatch"}
            {"hook": "Stop", "last_assistant_message": "secret", "model": "claude-opus-5-6", "effort": {"level": "high"}}
            {"print": "\r\n❯ \r\n? for shortcuts"}
            "#
        }
        "limit" => {
            r#"
            {"hook": "SessionStart"}
            {"hook": "UserPromptSubmit"}
            {"hook": "StopFailure", "error": "rate_limit"}
            {"print": "Usage limit reached\r\n❯ \r\n? for shortcuts"}
            "#
        }
        "error" => {
            r#"
            {"hook": "SessionStart"}
            {"hook": "UserPromptSubmit"}
            {"hook": "StopFailure", "error": "authentication_failed"}
            {"print": "Sign-in failed\r\n❯ \r\n? for shortcuts"}
            "#
        }
        // Gone in the middle of a turn, without any event. Resuming it works.
        "killed" => {
            r#"
            {"hook": "SessionStart"}
            {"hook": "UserPromptSubmit"}
            {"hook": "PreToolUse", "tool_name": "Bash", "tool_use_id": "1"}
            {"exit": 1}
            {"label": "resumed"}
            {"hook": "SessionStart"}
            {"print": "\r\n❯ \r\n? for shortcuts"}
            "#
        }
        // The end of the turn is only known from the reminder sent a minute later.
        "missing-stop" => {
            r#"
            {"hook": "SessionStart"}
            {"hook": "UserPromptSubmit"}
            {"hook": "PreToolUse", "tool_name": "Read", "tool_use_id": "1"}
            {"hook": "PostToolUse", "tool_name": "Read", "tool_use_id": "1"}
            {"hook": "Notification", "notification_type": "idle_prompt"}
            {"print": "\r\n❯ \r\n? for shortcuts"}
            "#
        }
        // A request overtaken by its own result, a call overtaken by the end of the turn, and that end
        // sent twice.
        "disorder" => {
            r#"
            {"hook": "SessionStart"}
            {"hook": "UserPromptSubmit"}
            {"hook": "PreToolUse", "tool_name": "Bash", "tool_use_id": "1"}
            {"hold": "request", "hook": "PermissionRequest", "tool_name": "Bash"}
            {"hook": "PostToolUse", "tool_name": "Bash", "tool_use_id": "1"}
            {"send": "request"}
            {"hold": "call", "hook": "PreToolUse", "tool_name": "Read", "tool_use_id": "2"}
            {"hold": "stop", "hook": "Stop"}
            {"send": "stop"}
            {"send": "call"}
            {"send": "stop"}
            {"print": "\r\n❯ \r\n? for shortcuts"}
            "#
        }
        _ => return None,
    })
}

/// Input as bytes, with arrows as escape sequences and Ctrl+C as a character.
fn raw_input() {
    // SAFETY: console mode change on our own input handle.
    unsafe {
        SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), ENABLE_VIRTUAL_TERMINAL_INPUT);
    }
}

fn wait_line() {
    let mut s = String::new();
    let _ = std::io::stdin().lock().read_line(&mut s);
}

fn console_size() -> (i16, i16) {
    // SAFETY: out-parameter call on our own console.
    unsafe {
        let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
        GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &mut info);
        let w = info.srWindow;
        (w.Right - w.Left + 1, w.Bottom - w.Top + 1)
    }
}

/// Fictional agent transcripts. No real session content.
fn scene(name: &str) -> String {
    let rule = "─".repeat(78);
    let prompt =
        format!("\x1b[90m{rule}\x1b[0m\r\n❯ \r\n\x1b[90m{rule}\x1b[0m\r\n  \x1b[90m? for shortcuts\x1b[0m");
    let ok = "\x1b[32m●\x1b[0m";
    let head = |task: &str| format!("\x1b[90m❯ {task}\x1b[0m\r\n\r\n");
    let body = match name {
        "permission" => format!(
            "{}{ok} I'll run the migration against the local test database.\r\n\r\n\x1b[90m{rule}\x1b[0m\r\n \x1b[1;34mBash command\x1b[0m\r\n\r\n   npm run db:migrate -- --env test\r\n   \x1b[90mApply pending schema migrations\x1b[0m\r\n\r\n Do you want to proceed?\r\n \x1b[34m❯ 1. Yes\x1b[0m\r\n   2. Yes, and don't ask again for npm run db:migrate\r\n   3. No, and tell Claude what to do differently\r\n\r\n \x1b[90mEsc to cancel\x1b[0m",
            head("add the invitations table")
        ),
        "question" => format!(
            "{}{ok} Two approaches fit here.\r\n\r\n\x1b[90m{rule}\x1b[0m\r\n \x1b[1mWhich cache strategy should I use?\x1b[0m\r\n\r\n \x1b[34m❯ 1. Stale-while-revalidate\x1b[0m\r\n     \x1b[90mFast reads, brief staleness\x1b[0m\r\n   2. Write-through\r\n     \x1b[90mAlways fresh, slower writes\x1b[0m\r\n\r\n \x1b[90mEnter to select · Esc to cancel\x1b[0m",
            head("speed up the listing page")
        ),
        "done" => format!(
            "{}{ok} \x1b[1mUpdate\x1b[0m(src/auth/session.ts)\r\n  ⎿  Added 14 lines, removed 6 lines\r\n     \x1b[90m41\x1b[0m   const session = await store.get(id);\r\n     \x1b[41;97m42 - if (session.expires < now) return null;\x1b[0m\r\n     \x1b[42;30m42 + if (session.expires <= now) return null;\x1b[0m\r\n\r\n{ok} \x1b[1mBash\x1b[0m(npm test)\r\n  ⎿  \x1b[32m✓\x1b[0m 128 tests passed\r\n\r\n{ok} Sessions now expire exactly at the boundary. All tests pass.\r\n\r\n{prompt}",
            head("fix the session expiry bug")
        ),
        "shell" => "\x1b[90mPS\x1b[0m \x1b[36mC:\\demo\\storefront\x1b[0m> npm run dev\r\n\r\n  \x1b[32m➜\x1b[0m  Local:   \x1b[36mhttp://localhost:5173/\x1b[0m\r\n  \x1b[32m➜\x1b[0m  ready in 412 ms\r\n\r\n\x1b[90m10:42:07\x1b[0m [vite] hmr update /src/Cart.tsx\r\n\x1b[90m10:42:31\x1b[0m [vite] hmr update /src/Cart.tsx\r\n".into(),
        _ => format!(
            "{}{ok} \x1b[1mRead\x1b[0m(src/search/index.ts)\r\n  ⎿  Read 212 lines\r\n\r\n{ok} \x1b[1mSearch\x1b[0m(pattern: \"tokenize\")\r\n  ⎿  Found 7 files\r\n\r\n{ok} The tokenizer is shared by three call sites. Splitting it first.\r\n\r\n\x1b[33m✻ Refactoring…\x1b[0m \x1b[90m(38s · esc to interrupt)\x1b[0m\r\n\r\n{prompt}",
            head("refactor the search indexer")
        ),
    };
    format!("\x1b[2J\x1b[H{body}")
}
