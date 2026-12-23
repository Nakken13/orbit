//! The complete hook path: a program inside a terminal runs `orbit-hook`, Orbit updates its state.

use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command as Process, Stdio};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use orbit::claude::policy::Locations;
use orbit::claude::server::Hub;
use orbit::claude::state::AgentState;
use orbit::terminal::Waker;
use parking_lot::Mutex;

struct Quiet;
impl Waker for Quiet {
    fn wake(&self, _: Duration) {}
}

const HOOK: &str = env!("CARGO_BIN_EXE_orbit-hook");

fn hook(env: &[(String, String)], payload: &str) -> (Duration, std::process::Output) {
    let start = Instant::now();
    let mut child = Process::new(HOOK)
        .envs(env.iter().cloned())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(payload.as_bytes());
    let out = child.wait_with_output().unwrap();
    (start.elapsed(), out)
}

fn payload(event: &str, session: &str, extra: &str) -> String {
    format!(r#"{{"hook_event_name":"{event}","session_id":"{session}","cwd":"C:/same"{extra}}}"#)
}

#[test]
fn concurrent_sessions_in_one_folder_stay_separate() {
    let toasts: Arc<Mutex<Vec<String>>> = Arc::default();
    let t = toasts.clone();
    let hub =
        Hub::start(Arc::new(Quiet), move |title, body, _| t.lock().push(format!("{title}: {body}"))).unwrap();
    hub.window_focused.store(false, Ordering::Relaxed);
    let a = hub.register("ta", "Alpha", Some("sa".into()), true);
    let b = hub.register("tb", "Beta", Some("sb".into()), true);
    let state = |id| hub.view(id).unwrap().snapshot.state;

    for (env, s) in [(&a, "sa"), (&b, "sb")] {
        let (_, out) = hook(env, &payload("SessionStart", s, r#","source":"startup""#));
        assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
        hook(env, &payload("UserPromptSubmit", s, r#","prompt":"secret""#));
    }
    assert_eq!((state("ta"), state("tb")), (AgentState::Working, AgentState::Working));

    hook(&a, &payload("PreToolUse", "sa", r#","tool_name":"Bash","tool_use_id":"1""#));
    hook(&a, &payload("PermissionRequest", "sa", r#","tool_name":"Bash","tool_input":{"command":"secret"}"#));
    assert_eq!((state("ta"), state("tb")), (AgentState::AwaitingPermission, AgentState::Working));

    // Acknowledging silences the alert without pretending the request is resolved.
    let v = hub.view("ta").unwrap();
    assert!(!v.acknowledged);
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(*toasts.lock(), ["Alpha: Permission for Bash"]);
    hub.acknowledge("ta");
    let v = hub.view("ta").unwrap();
    assert!(v.acknowledged && v.snapshot.state == AgentState::AwaitingPermission);

    hook(&a, &payload("PostToolUse", "sa", r#","tool_name":"Bash","tool_use_id":"1""#));
    hook(&a, &payload("Stop", "sa", ""));
    assert_eq!(state("ta"), AgentState::ResponseFinished);

    // Wrong token: rejected.
    let mut forged = b.clone();
    forged.iter_mut().find(|(k, _)| k == "ORBIT_HOOK_TOKEN").unwrap().1 = "0".repeat(32);
    hook(&forged, &payload("Stop", "sb", ""));
    assert_eq!(state("tb"), AgentState::Working);
    assert_eq!(hub.rejected.load(Ordering::Relaxed), 1);
}

#[test]
fn disabled_hooks_are_explained_at_launch_and_while_running() {
    let dir = std::env::temp_dir().join(format!("orbit-hooks-off-{}", orbit::platform::uuid_v4()));
    let project = dir.join("project");
    let config = dir.join("config");
    std::fs::create_dir_all(project.join(".claude")).unwrap();
    std::fs::create_dir_all(&config).unwrap();
    let env = BTreeMap::from([("CLAUDE_CONFIG_DIR".to_string(), Some(config.display().to_string()))]);
    let at = || Locations::new(Some(&project), &env).map(Locations::without_policies);
    let hub = Hub::start(Arc::new(Quiet), |_, _, _| {}).unwrap();
    let shown = |id| {
        let s = hub.view(id).unwrap().snapshot;
        (s.state, s.reason)
    };
    // Settings are read in the background.
    let becomes = |id, expected: &(AgentState, String)| {
        let end = Instant::now() + Duration::from_secs(10);
        while shown(id) != *expected {
            assert!(Instant::now() < end, "{id}: {:?}", shown(id));
            std::thread::sleep(Duration::from_millis(10));
        }
    };

    // Hooks on: nothing is claimed, the session is simply starting.
    let on = hub.register("on", "On", Some("s".into()), true);
    hub.check_settings("on", at());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(shown("on").0, AgentState::Starting);
    hook(&on, &payload("SessionStart", "s", r#","source":"startup""#));
    assert_eq!(shown("on").0, AgentState::Ready);

    // An unrelated change leaves the state alone. Turning hooks off replaces it, even when another
    // hook still reports before the change applies.
    let change = payload("ConfigChange", "s", r#","source":"user_settings","file_path":"C:/x""#);
    hook(&on, &change);
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(shown("on").0, AgentState::Ready);
    std::fs::write(config.join("settings.json"), r#"{"disableAllHooks": true}"#).unwrap();
    hook(&on, &change);
    hook(&on, &payload("UserPromptSubmit", "s", ""));
    assert_eq!(shown("on").0, AgentState::Working);
    let off = (AgentState::Unknown, "Hooks are turned off in your Claude settings".to_string());
    becomes("on", &off);

    let env_off = hub.register("off", "Off", Some("t".into()), true);
    hub.check_settings("off", at());
    becomes("off", &off);
    // An event proves this reading wrong; a later change with the same result is not believed.
    hook(&env_off, &payload("SessionStart", "t", r#","source":"startup""#));
    hook(&env_off, &payload("ConfigChange", "t", r#","source":"user_settings""#));
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(shown("off").0, AgentState::Ready);

    std::fs::write(project.join(r".claude\settings.json"), r#"{"disableAllHooks": false}"#).unwrap();
    hub.register("project", "Project", Some("u".into()), true);
    hub.check_settings("project", at());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(shown("project").0, AgentState::Starting);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn bridge_is_silent_and_fast_without_orbit() {
    let gone = [
        ("ORBIT_HOOK_PIPE".to_string(), r"\\.\pipe\orbit-gone".to_string()),
        ("ORBIT_TERMINAL_ID".into(), "x".into()),
        ("ORBIT_HOOK_TOKEN".into(), "y".into()),
    ];
    for (env, body) in [
        (&gone[..], payload("Stop", "s", "")),
        (&[], payload("Stop", "s", "")),
        (&gone[..], "{broken".into()),
    ] {
        // Best of several runs: process start-up on a saturated machine says nothing about the bridge.
        let best = (0..5)
            .map(|_| {
                let (t, out) = hook(env, &body);
                assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
                t
            })
            .min()
            .unwrap();
        assert!(best < Duration::from_millis(1500), "{best:?}");
    }
}

#[test]
fn every_concurrent_event_arrives() {
    let hub = Hub::start(Arc::new(Quiet), |_, _, _| {}).unwrap();
    let env = hub.register("t", "T", Some("s".into()), true);
    std::thread::scope(|scope| {
        for i in 0..12 {
            let env = &env;
            scope.spawn(move || {
                hook(env, &payload("PreToolUse", "s", &format!(r#","tool_name":"Read","tool_use_id":"{i}""#)))
            });
        }
    });
    assert_eq!(hub.accepted.load(Ordering::Relaxed), 12);
}
