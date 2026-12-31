//! Opens the real Claude Code UI in a pseudoconsole. Never submits a prompt.
use orbit::claude::{hooks::*, server::Hub};
use orbit::{pty::Command, terminal::*};
use std::{sync::Arc, time::Duration};
struct W;
impl Waker for W {
    fn wake(&self, _: Duration) {}
}
fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let cli = Cli::discover(None).expect("claude not found");
    println!("{cli:?} integrated={}", cli.integrated());
    let hub = Hub::start(Arc::new(W), |_, _, _| {}).unwrap();
    let id = orbit::platform::uuid_v4();
    let bridge = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("orbit-hook.exe");
    let settings = write_settings(&dir.join("runtime"), &bridge, cli.version.unwrap()).unwrap();
    let conv = Conversation::New(id.clone());
    let mut args = arguments(&Launch {
        settings: Some(&settings),
        conversation: &conv,
        model: None,
        effort: None,
        extra: &[],
    })
    .unwrap();
    if let Some(f) = std::env::args().nth(3) {
        args.extend(["--debug-file".into(), f.into()]);
    }
    let mut env: std::collections::BTreeMap<_, _> =
        inherited_session_vars().into_iter().map(|k| (k, None)).collect();
    env.extend(hub.register("t", "probe", Some(id), true).into_iter().map(|(k, v)| (k, Some(v))));
    let c = Command { program: cli.launch.program, args, cwd: Some(dir), env };
    let t =
        Terminal::spawn(&c, GridSize { cols: 100, rows: 30 }, 1000, Arc::new(W), |c| println!("exit {c}"))
            .unwrap();
    hub.set_owner("t", t.pty().owner_check());
    let show = |label: &str| {
        println!(
            "===== {label} mode={:?} state={:?} accepted={:?} rejected={:?}\n{}",
            t.mode(),
            hub.view("t").unwrap().snapshot.state,
            hub.accepted,
            hub.rejected,
            t.screen_text()
        );
    };
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(40)
        && (t.screen_text().trim().is_empty() || t.quiet_for().is_some_and(|q| q < Duration::from_secs(2)))
    {
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("painted after {:?}, {} bytes", start.elapsed(), t.bytes_received());
    show("startup");
    if std::env::args().nth(2).as_deref() == Some("type") {
        t.send(b"first").unwrap();
        t.send(b"\x1b\r").unwrap();
        t.send("deuxième 漢".as_bytes()).unwrap();
        std::thread::sleep(Duration::from_secs(2));
        show("multiline draft, not submitted");
        t.resize(GridSize { cols: 70, rows: 24 });
        std::thread::sleep(Duration::from_secs(2));
        show("resized");
    }
    t.pty().close(Duration::from_secs(4));
    std::thread::sleep(Duration::from_secs(5));
    println!(
        "running after close: {} state={:?} accepted={:?}",
        t.pty().is_running(),
        hub.view("t").unwrap().snapshot.state,
        hub.accepted
    );
}
