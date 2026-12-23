//! Claude Code hook bridge.
//!
//! Reads a hook payload from stdin, reduces it to lifecycle fields and hands it to Orbit over a
//! local named pipe. It prints nothing and always exits 0, so it can never influence a permission
//! decision, and a watchdog bounds its lifetime when Orbit is gone or busy.

use std::io::Read;

use orbit::claude::bridge::{Destination, LIFETIME, reduce};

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
    let orbit = Destination::from_env()?;
    let mut payload = Vec::new();
    std::io::stdin().lock().take(MAX_PAYLOAD).read_to_end(&mut payload).ok()?;
    let mut event = reduce(&payload)?;
    drop(payload);
    event.at = at;
    orbit.send(event)
}
