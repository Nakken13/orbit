//! Deterministic terminal program for tests, benchmarks and screenshots. Never contacts Claude.
//!
//! `orbit-fixture <mode> [args]`

use std::io::{BufRead, Read, Write};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Console::*;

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
            // SAFETY: console mode change on our own input handle.
            unsafe {
                SetConsoleMode(GetStdHandle(STD_INPUT_HANDLE), ENABLE_VIRTUAL_TERMINAL_INPUT);
            }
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

/// Stands in for the Claude CLI: shows a scripted screen and runs the hooks from `--settings` the
/// way the real program does, so the whole attention pipeline is exercised without any model.
/// `ORBIT_FIXTURE_SCENE` names the screen.
fn fake_claude(args: &[String]) {
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
    let name = std::env::var("ORBIT_FIXTURE_SCENE").unwrap_or_default();
    let session = value("--session-id").or(value("--resume")).cloned().unwrap_or_default();
    let mut out = std::io::stdout().lock();
    write!(out, "{}", scene(&name)).unwrap();
    out.flush().unwrap();
    let settings: serde_json::Value = value("--settings")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let fire = |event: &str, extra: serde_json::Value| {
        let mut payload = serde_json::json!({ "session_id": session, "hook_event_name": event });
        if let (Some(p), Some(e)) = (payload.as_object_mut(), extra.as_object()) {
            p.extend(e.clone());
        }
        let Some(command) = settings["hooks"][event][0]["hooks"][0]["command"].as_str() else { return };
        let child = std::process::Command::new(command).stdin(std::process::Stdio::piped()).spawn();
        if let Ok(mut c) = child {
            let _ = c.stdin.take().map(|mut i| i.write_all(payload.to_string().as_bytes()));
            let _ = c.wait();
        }
    };
    let none = || serde_json::json!({});
    fire("SessionStart", serde_json::json!({ "source": "startup" }));
    if name != "ready" {
        fire("UserPromptSubmit", none());
    }
    match name.as_str() {
        "permission" => fire("PermissionRequest", serde_json::json!({ "tool_name": "Bash" })),
        "question" => {
            fire("PreToolUse", serde_json::json!({ "tool_name": "AskUserQuestion", "tool_use_id": "q1" }))
        }
        "done" => fire("Stop", none()),
        "limit" => fire("StopFailure", serde_json::json!({ "error": "rate_limit" })),
        "error" => fire("StopFailure", serde_json::json!({ "error": "authentication_failed" })),
        _ => {}
    }
    drop(out);
    std::thread::sleep(Duration::from_secs(36_000));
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
