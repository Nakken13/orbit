//! Claude Code hook bridge.
//!
//! Reads a hook payload from stdin, reduces it to lifecycle fields and hands it to Orbit over a
//! local named pipe. It prints nothing and always exits 0, so it can never influence a permission
//! decision, and a watchdog bounds its lifetime when Orbit is gone or busy.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use orbit::claude::bridge::{ENV_PIPE, ENV_TERMINAL, ENV_TOKEN, reduce};

const LIFETIME: Duration = Duration::from_millis(700);
const MAX_PAYLOAD: u64 = 64 * 1024 * 1024;

fn main() {
    let at = orbit::platform::filetime_now();
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(|| {
        std::thread::sleep(LIFETIME);
        std::process::exit(0);
    });
    let _ = forward(at);
    std::process::exit(0);
}

fn forward(at: u64) -> Option<()> {
    let env = |k| std::env::var(k).ok().filter(|v: &String| !v.is_empty());
    let (pipe, terminal, token) = (env(ENV_PIPE)?, env(ENV_TERMINAL)?, env(ENV_TOKEN)?);
    if !pipe.starts_with(r"\\.\pipe\orbit-") {
        return None;
    }
    let mut payload = Vec::new();
    std::io::stdin().lock().take(MAX_PAYLOAD).read_to_end(&mut payload).ok()?;
    let mut event = reduce(&payload)?;
    drop(payload);
    (event.at, event.terminal, event.token) = (at, terminal, token);
    let message = serde_json::to_vec(&event).ok()?;

    let deadline = Instant::now() + Duration::from_millis(400);
    let mut file = loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(&pipe) {
            Ok(f) => break f,
            // ERROR_PIPE_BUSY: every server instance is serving another hook.
            Err(e) if e.raw_os_error() == Some(231) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => return None,
        }
    };
    file.write_all(&message).ok()?;
    // One acknowledgement byte keeps this process alive until Orbit has identified it, and keeps
    // sequential hooks in order.
    let _ = file.read(&mut [0u8; 1]);
    Some(())
}
