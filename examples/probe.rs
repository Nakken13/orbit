use orbit::{pty::Command, terminal::*};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
struct W;
impl Waker for W {
    fn wake(&self, _: Duration) {}
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let c = Command {
        program: a[0].clone().into(),
        args: a[1..].iter().map(Into::into).collect(),
        ..Default::default()
    };
    let t =
        Terminal::spawn(&c, GridSize { cols: 80, rows: 24 }, 1000, Arc::new(W), |c| eprintln!("exit {c}"))
            .unwrap();
    let s = Instant::now();
    for _ in 0..12 {
        std::thread::sleep(Duration::from_millis(500));
        let txt = t.screen_text();
        println!(
            "{:?} bytes={} mode={:?} last={:?}",
            s.elapsed(),
            t.bytes_received(),
            t.mode(),
            txt.lines().rfind(|l| !l.trim().is_empty())
        );
    }
}
