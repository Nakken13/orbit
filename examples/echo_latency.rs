//! Round trip of one key through the pseudoconsole and back, without any window.
use std::sync::Arc;
use std::time::{Duration, Instant};
struct W;
impl orbit::terminal::Waker for W {
    fn wake(&self, _: Duration) {}
}
fn main() {
    let exe = std::env::current_exe().unwrap();
    let c = orbit::pty::Command {
        program: exe.parent().unwrap().parent().unwrap().join("orbit-fixture.exe"),
        args: vec!["raw".into()],
        ..Default::default()
    };
    let t = orbit::terminal::Terminal::spawn(
        &c,
        orbit::terminal::GridSize { cols: 100, rows: 30 },
        100,
        Arc::new(W),
        |_| {},
    )
    .unwrap();
    while !t.screen_text().contains("raw ready") {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(500));
    let mut v: Vec<f32> = (0..80)
        .map(|_| {
            let before = t.bytes_received();
            let start = Instant::now();
            t.send(b"a").unwrap();
            while t.bytes_received() == before {
                std::thread::sleep(Duration::from_micros(200));
            }
            let e = start.elapsed().as_secs_f32() * 1000.0;
            std::thread::sleep(Duration::from_millis(45));
            e
        })
        .collect();
    v.sort_by(f32::total_cmp);
    println!("pseudoconsole echo p50 {:.1} p95 {:.1} max {:.1} ms", v[40], v[76], v[79]);
}
