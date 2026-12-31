//! The complete hook path: a program inside a terminal runs `orbit-hook`, Orbit updates its state.

use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command as Process, Stdio};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use orbit::claude::activity::{Activity, ActivityKind};
use orbit::claude::bridge::{ENV_TERMINAL, ENV_TOKEN, HookEvent, LIFETIME};
use orbit::claude::feed::{Cursor, EventKind, Feed};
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

/// An event as the pipe delivers it, without the time and the risks of a program that sends it.
fn event(env: &[(String, String)], name: &str, at: u64, tool: &str) -> HookEvent {
    let value = |key: &str| env.iter().find(|(k, _)| k == key).unwrap().1.clone();
    HookEvent {
        terminal: value(ENV_TERMINAL),
        token: value(ENV_TOKEN),
        at,
        event: name.into(),
        session: "s".into(),
        tool: Some(tool.into()),
        tool_use: (name != "PermissionRequest").then(|| at.to_string()),
        ..Default::default()
    }
}

/// What this reader has not seen yet.
fn told(hub: &Hub, cursor: &mut Cursor) -> Vec<EventKind> {
    hub.feed.read(cursor, Duration::ZERO).reports.into_iter().map(|r| r.event.kind).collect()
}

#[test]
fn hooks_never_wait_for_a_reader() {
    let hub = Hub::start(Arc::new(Quiet), |_, _, _| {}).unwrap();
    let env = hub.register("t", "T", Some("s".into()), true);
    let total = Feed::CAPACITY as u64 + 500;
    for at in 1..=total {
        assert!(hub.accept(&event(&env, "PreToolUse", at, "Read"), None));
    }
    let batch = hub.feed.read(&mut Cursor::default(), Duration::ZERO);
    assert_eq!((batch.lost, batch.reports.len()), (500, Feed::CAPACITY));
    let last = batch.reports.last().unwrap();
    assert_eq!((last.terminal.as_str(), last.event.at), ("t", total));
}

#[test]
fn the_end_of_a_program_is_told_once_and_only_for_its_own_run() {
    let hub = Hub::start(Arc::new(Quiet), |_, _, _| {}).unwrap();
    let mut cursor = Cursor::default();
    let mut told = || told(&hub, &mut cursor);
    let token = |env: &[(String, String)]| event(env, "", 0, "").token;
    let begin = |env: &[(String, String)]| {
        hub.accept(&event(env, "UserPromptSubmit", 1, ""), None);
        hub.accept(&event(env, "PreToolUse", 2, "Bash"), None);
    };
    let old = hub.register("t", "T", Some("s".into()), true);
    begin(&old);
    assert_eq!(told(), [EventKind::PromptSubmitted, EventKind::ToolStarted("Bash".into())]);
    let new = hub.register("t", "T", Some("s".into()), true);
    assert_eq!(told(), [EventKind::Exited], "replaced by a restart");
    begin(&new);
    told();
    hub.exited("t", &token(&old));
    assert_eq!(told(), [], "the replaced program may end later");
    assert!(hub.view("t").unwrap().snapshot.detail.activity.is_some());
    hub.exited("t", &token(&new));
    hub.exited("t", &token(&new));
    assert_eq!(told(), [EventKind::Exited]);
    let shown = hub.view("t").unwrap().snapshot;
    // A conversation is only saved for resuming while its last state shows that it began.
    assert_eq!((shown.detail.activity, shown.state), (None, AgentState::Working));
    hub.remove("t");
    assert_eq!(told(), [], "already told");

    let asking = hub.register("u", "U", Some("s".into()), true);
    hub.accept(&event(&asking, "PermissionRequest", 1, "Bash"), None);
    told();
    hub.remove("u");
    assert_eq!(told(), [EventKind::Exited], "closing the terminal ends its request");
    hub.register("v", "V", Some("s".into()), true);
    hub.remove("v");
    assert_eq!(told(), [], "never heard of");
}

#[test]
fn only_a_new_state_is_drawn_at_once() {
    #[derive(Default)]
    struct Delays(Mutex<Vec<Duration>>);
    impl Waker for Delays {
        fn wake(&self, delay: Duration) {
            self.0.lock().push(delay);
        }
    }
    let delays = Arc::new(Delays::default());
    let hub = Hub::start(delays.clone(), |_, _, _| {}).unwrap();
    let env = hub.register("t", "T", Some("s".into()), true);
    let wakes = |name: &str, at: u64| {
        hub.accept(&event(&env, name, at, "Bash"), None);
        std::mem::take(&mut *delays.0.lock())
    };
    assert_eq!(wakes("UserPromptSubmit", 1), [Duration::ZERO]);
    assert_eq!(wakes("PreToolUse", 2), [Duration::from_secs(1)]);
    assert_eq!(wakes("PermissionRequest", 3), [Duration::ZERO]);
}

/// Fake sessions that play a script, seen from Orbit: terminal, real hooks, state.
mod scripted {
    use std::path::{Path, PathBuf};
    use std::process::Output;
    use std::sync::OnceLock;

    use orbit::claude::hooks::{Conversation, Launch, Version, arguments, write_settings};
    use orbit::platform::process::pid_usage;
    use orbit::platform::uuid_v4;
    use orbit::pty::Command;
    use orbit::terminal::{GridSize, Terminal};

    use super::*;

    const FIXTURE: &str = env!("CARGO_BIN_EXE_orbit-fixture");
    /// What every script prints once its last event is delivered.
    const END: &str = "? for shortcuts";

    const APPROVAL: &str = "AwaitingPermission: Permission for Bash";
    const FINISHED: &str = "ResponseFinished: Response finished";

    /// Writes down each state Orbit shows. A hook ends only after this ran, so none is skipped.
    #[derive(Default)]
    struct Journal {
        hub: OnceLock<Arc<Hub>>,
        states: Mutex<Vec<String>>,
        /// Each activity shown, or none, and since when.
        activities: Mutex<Vec<(u64, Option<Activity>)>>,
    }

    impl Waker for Journal {
        fn wake(&self, _: Duration) {
            let Some(hub) = self.hub.get() else { return };
            let Some(view) = hub.view("t") else { return };
            let s = view.snapshot;
            let mut activities = self.activities.lock();
            if activities.last().map(|a| &a.1) != Some(&s.detail.activity) {
                activities.push((hub.now_ms(), s.detail.activity.clone()));
            }
            drop(activities);
            let mut text = format!("{:?}", s.state);
            if !s.reason.is_empty() {
                text += &format!(": {}", s.reason);
            }
            if s.subagents > 0 {
                text += &format!(" +{}", s.subagents);
            }
            if let Some(a) = &s.detail.activity {
                text += &format!(" ({:?})", a.kind);
            }
            let mut states = self.states.lock();
            if states.last() != Some(&text) {
                states.push(text);
            }
        }
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("orbit-scripted-{}", uuid_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, name: &str, text: &str) -> String {
            let path = self.0.join(name);
            std::fs::write(&path, text).unwrap();
            path.display().to_string()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The bridge gives up after 0.7 s rather than delay Claude, so a stalled computer loses events. The
    /// fixture says so on its screen: that play proves nothing and is played again.
    struct Lost;

    const LOST: &str = "may be lost";

    /// Repeats `play` until it went undisturbed this many times.
    fn undisturbed(times: usize, play: impl Fn() -> Result<(), Lost>) {
        let (mut good, mut lost) = (0, 0);
        while good < times {
            match play() {
                Ok(()) => good += 1,
                Err(Lost) => lost += 1,
            }
            assert!(lost <= 10, "this computer is too busy to deliver hooks in time");
        }
    }

    struct Play {
        journal: Arc<Journal>,
        hub: Arc<Hub>,
        terminal: Terminal,
    }

    impl Play {
        /// Starts the fixture with the command line and the settings Orbit gives to Claude Code.
        fn start(dir: &Path, script: &str, conversation: &Conversation) -> Self {
            let journal = Arc::new(Journal::default());
            let hub = Hub::start(journal.clone(), |_, _, _| {}).unwrap();
            let _ = journal.hub.set(hub.clone());
            let id = match conversation {
                Conversation::New(id) | Conversation::Resume(id) => Some(id.clone()),
                Conversation::Pick => None,
            };
            let mut env: BTreeMap<_, _> =
                hub.register("t", "T", id, true).into_iter().map(|(k, v)| (k, Some(v))).collect();
            env.insert("ORBIT_FIXTURE_SCRIPT".into(), Some(script.into()));
            env.insert("ORBIT_FIXTURE_HOME".into(), Some(dir.display().to_string()));
            let settings = write_settings(dir, Path::new(HOOK), Version(2, 1, 357)).unwrap();
            let launch =
                Launch { settings: Some(&settings), conversation, model: None, effort: None, extra: &[] };
            let (h, token) = (hub.clone(), env[ENV_TOKEN].clone().unwrap());
            let command =
                Command { program: FIXTURE.into(), args: arguments(&launch).unwrap(), cwd: None, env };
            let size = GridSize { cols: 100, rows: 30 };
            let exited = move |_| h.exited("t", &token);
            let terminal = Terminal::spawn(&command, size, 100, Arc::new(Quiet), exited).unwrap();
            hub.set_owner("t", terminal.pty().owner_check());
            Self { journal, hub, terminal }
        }

        fn until(&self, what: &str, done: impl Fn() -> bool) -> Result<(), Lost> {
            let end = Instant::now() + Duration::from_secs(20);
            while !done() {
                let screen = self.terminal.screen_text();
                if screen.contains(LOST) {
                    return Err(Lost);
                }
                let states = self.journal.states.lock().clone();
                assert!(Instant::now() < end, "no {what}; states {states:?}; screen:\n{screen}");
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        }

        fn shows(&self, text: &str) -> Result<(), Lost> {
            self.until(text, || self.terminal.screen_text().contains(text))
        }

        /// Waits for the last of `states`, then compares all of them.
        fn reaches(&self, states: &[&str]) -> Result<(), Lost> {
            self.until(&format!("{states:?}"), || self.journal.states.lock().len() >= states.len())?;
            let seen = self.journal.states.lock().clone();
            if seen != states {
                // The message about a lost event may still be on its way to the screen.
                std::thread::sleep(Duration::from_millis(500));
                if self.terminal.screen_text().contains(LOST) {
                    return Err(Lost);
                }
            }
            assert_eq!(seen, states);
            Ok(())
        }

        fn exits(&self) -> Result<Option<u32>, Lost> {
            self.until("exit", || self.terminal.pty().exit_code().is_some())?;
            Ok(self.terminal.pty().exit_code())
        }

        /// Everything told since the start.
        fn told(&self) -> Vec<EventKind> {
            told(&self.hub, &mut Cursor::default())
        }

        fn press(&self, keys: &str) {
            self.terminal.send(keys.as_bytes()).unwrap();
        }
    }

    /// Plays a script ten times. Each step is a state, and the key pressed once it shows. `ending` waits
    /// for the end of the story.
    fn ten_times(script: &str, steps: &[(&str, &str)], ending: impl Fn(&Play) -> Result<(), Lost>) {
        let states: Vec<&str> = steps.iter().map(|s| s.0).collect();
        undisturbed(10, || {
            let dir = Folder::new();
            let play = Play::start(&dir.0, script, &Conversation::New(uuid_v4()));
            for (i, (_, key)) in steps.iter().enumerate().filter(|(_, s)| !s.1.is_empty()) {
                play.reaches(&states[..=i])?;
                play.press(key);
            }
            ending(&play)?;
            play.reaches(&states)?;
            assert_eq!(play.hub.rejected.load(Ordering::Relaxed), 0);
            Ok(())
        });
    }

    fn at_the_prompt(play: &Play) -> Result<(), Lost> {
        play.shows(END)
    }

    #[test]
    fn permission_approved() {
        let steps = [
            ("Ready", ""),
            ("Working", ""),
            ("Working (Running)", ""),
            (APPROVAL, "1"),
            ("Working", ""),
            (FINISHED, ""),
        ];
        ten_times("permission", &steps, at_the_prompt);
    }

    #[test]
    fn permission_refused_with_a_comment() {
        let steps = [
            ("Ready", ""),
            ("Working", ""),
            ("Working (Running)", ""),
            (APPROVAL, "3"),
            ("Working", ""),
            (FINISHED, ""),
        ];
        ten_times("permission", &steps, at_the_prompt);
    }

    #[test]
    fn permission_refused_with_escape() {
        let steps = [
            ("Ready", ""),
            ("Working", ""),
            ("Working (Running)", ""),
            (APPROVAL, "\x1b"),
            ("Ready: Interrupted", ""),
        ];
        ten_times("permission", &steps, at_the_prompt);
    }

    #[test]
    fn question_answered() {
        let asked = "AwaitingUserInput: Claude asked a question";
        let steps = [("Ready", ""), ("Working", ""), (asked, "\r"), ("Working", ""), (FINISHED, "")];
        ten_times("question", &steps, at_the_prompt);
    }

    #[test]
    fn two_parallel_permissions() {
        let steps = [
            ("Ready", ""),
            ("Working", ""),
            ("Working (Running)", ""),
            (APPROVAL, "1"),
            ("AwaitingPermission: Permission for Edit", "1"),
            ("Working", ""),
            (FINISHED, ""),
        ];
        ten_times("parallel", &steps, at_the_prompt);
    }

    #[test]
    fn subagents() {
        let steps = [
            ("Ready", ""),
            ("Working", ""),
            ("Working +1", ""),
            ("Working +2", ""),
            ("AwaitingPermission: Subagent: Permission for Bash +2", "1"),
            ("Working +2", ""),
            ("Working +1", ""),
            // The main turn ends first; the last subagent wakes the session when it reports back.
            ("Working: Background agents are still running +1", ""),
            ("Working: Background agents are still running", ""),
            ("Working", ""),
            (FINISHED, ""),
        ];
        ten_times("subagents", &steps, at_the_prompt);
    }

    #[test]
    fn limit() {
        let limited = "RateLimited: Usage or rate limit reached";
        ten_times("limit", &[("Ready", ""), ("Working", ""), (limited, "")], at_the_prompt);
    }

    #[test]
    fn error() {
        let failed = "BlockingError: Sign-in failed";
        ten_times("error", &[("Ready", ""), ("Working", ""), (failed, "")], at_the_prompt);
    }

    #[test]
    fn killed() {
        ten_times("killed", &[("Ready", ""), ("Working", ""), ("Working (Running)", "")], |play| {
            assert_eq!(play.exits()?, Some(1));
            // Without any event of its own: Orbit saw the process end.
            play.until("exit event", || play.told().last() == Some(&EventKind::Exited))
        });
    }

    #[test]
    fn missing_stop() {
        let steps =
            [("Ready", ""), ("Working", ""), ("Working (Reading)", ""), ("Working", ""), ("Idle", "")];
        ten_times("missing-stop", &steps, at_the_prompt);
    }

    #[test]
    fn duplicated_and_reordered_events() {
        // The request overtaken by its own result never shows.
        let steps =
            [("Ready", ""), ("Working", ""), ("Working (Running)", ""), ("Working", ""), (FINISHED, "")];
        ten_times("disorder", &steps, |play| {
            play.shows(END)?;
            // Four hooks, then four deliveries that change nothing: only the count proves them.
            assert_eq!(play.hub.accepted.load(Ordering::Relaxed), 8);
            Ok(())
        });
    }

    #[test]
    fn each_activity_shows_with_its_duration() {
        use ActivityKind::*;
        // The waits of the script, and the number of hooks that ran meanwhile.
        let expected =
            [(Reading, 100, 1), (Searching, 50, 1), (Editing, 50, 1), (Delegating, 50, 5), (Running, 300, 1)];
        undisturbed(3, || {
            let dir = Folder::new();
            let play = Play::start(&dir.0, "activity", &Conversation::New(uuid_v4()));
            play.shows(END)?;
            let shown = play.journal.activities.lock().clone();
            let seen: Vec<(ActivityKind, u64)> = shown
                .windows(2)
                .filter_map(|w| w[0].1.as_ref().map(|a| (a.kind, w[1].0 - a.since_ms)))
                .collect();
            assert_eq!(seen.iter().map(|a| a.0).collect::<Vec<_>>(), expected.map(|e| e.0), "{shown:?}");
            for ((kind, took), (_, wait, hooks)) in seen.into_iter().zip(expected) {
                // Clocks count whole milliseconds. A slower hook would have been reported as lost. One
                // more for the end of the first hook and for a wait that lasts too long.
                let most = wait + (hooks + 1) * LIFETIME.as_millis() as u64;
                assert!(took + 1 >= wait && took <= most, "{kind:?}: {took}");
            }

            let shown = play.hub.view("t").unwrap().snapshot;
            assert_eq!(
                (shown.detail.model.as_deref(), shown.detail.effort.as_deref()),
                (Some("claude-opus-5-6"), Some("high"))
            );
            let batch = play.hub.feed.read(&mut Cursor::default(), Duration::ZERO);
            assert_eq!((batch.lost, batch.reports.len()), (0, 9), "{batch:?}");
            let known = format!("{shown:?}{batch:?}");
            assert!(!known.contains("secret"), "{known}");
            Ok(())
        });
    }

    #[test]
    fn a_story_is_told_in_order() {
        let bash = || Some("Bash".to_owned());
        undisturbed(1, || {
            let dir = Folder::new();
            let play = Play::start(&dir.0, "permission", &Conversation::New(uuid_v4()));
            play.press("1");
            play.shows(END)?;
            let expected = [
                EventKind::SessionStarted,
                EventKind::PromptSubmitted,
                EventKind::ToolStarted("Bash".into()),
                EventKind::PermissionRequested(bash()),
                EventKind::PermissionResolved(bash()),
                EventKind::ResponseFinished,
            ];
            assert_eq!(play.told(), expected);
            Ok(())
        });
    }

    /// `cargo test --test hooks cost -- --ignored --nocapture`, with nothing else running.
    /// Counts what Orbit does to receive and apply events, not the hook programs nor the drawing.
    #[test]
    #[ignore = "a measurement, 20 s"]
    fn cost_of_a_busy_session() {
        use orbit::platform::process::own_usage;
        let dir = Folder::new();
        let mut lines = String::from("{\"hook\": \"SessionStart\"}\n{\"hook\": \"UserPromptSubmit\"}\n");
        let json = |v: serde_json::Value| format!("{v}\n");
        use serde_json::json;
        for i in 0..2000 {
            let event = if i % 2 == 0 { "PreToolUse" } else { "PostToolUse" };
            let id = (i / 2).to_string();
            lines += &json(json!({ "hold": "e", "hook": event, "tool_name": "Read", "tool_use_id": id }));
            lines += &json(json!({ "send": "e" }));
            // About 60 events per second: the budget is for 50.
            lines += &json(json!({ "wait": 16 }));
        }
        let script = dir.write("busy.jsonl", &lines);
        let play = Play::start(&dir.0, &script, &Conversation::New(uuid_v4()));
        std::thread::sleep(Duration::from_secs(2));
        let events = || play.hub.accepted.load(Ordering::Relaxed);
        let (start, before, from) = (Instant::now(), own_usage(), events());
        std::thread::sleep(Duration::from_secs(15));
        let (time, after, count) = (start.elapsed(), own_usage(), events() - from);
        let rate = f64::from(count) / time.as_secs_f64();
        let used = Duration::from_nanos((after.cpu_time - before.cpu_time) * 100);
        let share = used.as_secs_f64() / time.as_secs_f64() * 100.0;
        let grown = after.private_bytes as i64 - before.private_bytes as i64;
        println!("{rate:.0} events/s, {share:.2}% of one processor, {grown} bytes more");
        assert!(rate >= 50.0 && share < 1.0);
    }

    #[test]
    fn a_request_waits_for_its_key_without_using_the_processor() {
        undisturbed(1, || {
            let dir = Folder::new();
            let play = Play::start(&dir.0, "permission", &Conversation::New(uuid_v4()));
            let waiting = ["Ready", "Working", "Working (Running)", APPROVAL];
            play.reaches(&waiting)?;
            let events = play.hub.accepted.load(Ordering::Relaxed);
            // Neither an unrelated key nor an arrow, which starts with the byte of Escape.
            play.press("x");
            play.press("\x1b[A");
            std::thread::sleep(Duration::from_millis(300));
            let cpu = || pid_usage(play.terminal.pty().pid()).unwrap().cpu_time;
            let before = cpu();
            std::thread::sleep(Duration::from_millis(1500));
            let used = Duration::from_nanos((cpu() - before) * 100);
            // One tick of the Windows accounting is 15.6 ms.
            assert!(used < Duration::from_millis(16), "{used:?}");
            assert_eq!(play.hub.accepted.load(Ordering::Relaxed), events);
            play.reaches(&waiting)?;
            play.press("1");
            play.shows(END)?;
            play.reaches(&["Ready", "Working", "Working (Running)", APPROVAL, "Working", FINISHED])?;
            Ok(())
        });
    }

    #[test]
    fn a_file_waits_branches_and_exits() {
        undisturbed(1, || {
            let dir = Folder::new();
            let script = dir.write(
                "story.jsonl",
                r#"
            # Comments and empty lines are skipped.
            {"print": "choose"}
            {"wait": 300}
            {"key": {"\u001b[A": "arrow"}}
            {"label": "arrow"}
            {"key": {"\u0003": "interrupt"}}
            {"label": "interrupt"}
            {"key": {"a": "first", "b": "second"}}
            {"label": "first"}
            {"exit": 4}
            {"label": "second"}
            {"wait": 300}
            {"key": {"any": "end"}}
            {"exit": 5}
            {"label": "end"}
            {"exit": 6}
            "#,
            );
            // Before the first wait can begin: "choose" is seen some time after it was printed.
            let start = Instant::now();
            let play = Play::start(&dir.0, &script, &Conversation::New(uuid_v4()));
            play.shows("choose")?;
            // Keys typed ahead are kept for the next step that waits for one.
            play.press("\x1b[A\x03xbz");
            assert_eq!(play.exits()?, Some(6));
            assert!(start.elapsed() >= Duration::from_millis(600));
            Ok(())
        });
    }

    #[test]
    fn a_killed_session_resumes_ready() {
        undisturbed(1, || {
            let dir = Folder::new();
            let id = uuid_v4();
            let play = Play::start(&dir.0, "killed", &Conversation::New(id.clone()));
            play.exits()?;
            let play = Play::start(&dir.0, "killed", &Conversation::Resume(id.clone()));
            play.shows(END)?;
            play.reaches(&["Ready"])?;
            drop(play);

            let play = Play::start(&dir.0, "killed", &Conversation::Pick);
            play.shows(&id)?;
            play.press("1");
            play.shows(END)?;
            play.reaches(&["Ready"])?;
            assert_eq!(play.hub.view("t").unwrap().snapshot.session, Some(id.clone()));
            Ok(())
        });
    }

    /// Runs the fixture without a terminal. `sort` as the hook program prints the payloads.
    fn run(dir: &Folder, script: &str, args: &[&str]) -> Output {
        let hook = r#"[{"hooks": [{"command": "sort"}]}]"#;
        let settings = dir.write("s.json", &format!(r#"{{"hooks": {{"SessionStart": {hook}}}}}"#));
        fixture(dir, script, &[&["--settings", &settings], args].concat())
    }

    fn fixture(dir: &Folder, script: &str, args: &[&str]) -> Output {
        let mut child = Process::new(FIXTURE)
            .args(args)
            .env("ORBIT_FIXTURE_SCRIPT", script)
            .env("ORBIT_FIXTURE_HOME", dir.0.join("home"))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() > end {
                child.kill().unwrap();
                panic!("still running: {script} {args:?}");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        child.wait_with_output().unwrap()
    }

    #[test]
    fn conversations_are_remembered_like_the_real_ones() {
        let dir = Folder::new();
        let start = r#"{"hook": "SessionStart"}"#;
        let prompt = r#"{"hook": "UserPromptSubmit"}"#;
        let talk = dir.write("talk.jsonl", &format!("{start}\n{prompt}\n{{\"exit\": 0}}"));
        let silent = dir.write("silent.jsonl", &format!("{start}\n{{\"exit\": 0}}"));
        let started = |out: &Output, source: &str, id: &str| {
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(out.status.success(), "{out:?}");
            assert!(text.contains(&format!(r#""source":"{source}""#)) && text.contains(id), "{text}");
        };
        let refused = |out: &Output, error: &str| {
            let text = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(out.status.code(), Some(1), "{out:?}");
            assert!(text.contains(error) && out.stdout.is_empty(), "{out:?}");
        };
        let id = uuid_v4();
        let missing = format!("No conversation found with session ID: {id}");

        refused(&run(&dir, &talk, &["--resume", &id]), &missing);
        // A conversation exists from its first prompt.
        started(&run(&dir, &silent, &["--session-id", &id]), "startup", &id);
        refused(&run(&dir, &talk, &["--resume", &id]), &missing);
        started(&run(&dir, &talk, &["--session-id", &id]), "startup", &id);
        started(&run(&dir, &talk, &["--resume", &id]), "resume", &id);
        refused(&run(&dir, &talk, &["--session-id", &id]), "is already in use");
        refused(&run(&dir, &talk, &["--session-id", "../x"]), "Invalid session ID");

        // After `/clear` the prompt belongs to the new conversation, delivered late or not.
        for (prompt, send) in [("", ""), (r#""hold": "p", "#, r#"{"send": "p"}"#)] {
            let (old, new) = (uuid_v4(), uuid_v4());
            let prompt = format!(r#"{{{prompt}"hook": "UserPromptSubmit", "session_id": "{new}"}}"#);
            let clear = dir.write("clear.jsonl", &format!("{start}\n{prompt}\n{send}\n{{\"exit\": 0}}"));
            started(&run(&dir, &clear, &["--session-id", &old]), "startup", &old);
            started(&run(&dir, &talk, &["--resume", &new]), "resume", &new);
            refused(&run(&dir, &talk, &["--resume", &old]), "No conversation found");
        }
    }

    #[test]
    fn a_hook_past_the_limit_is_reported() {
        let dir = Folder::new();
        let slow = dir.write("slow.cmd", "@ping -n 2 127.0.0.1 > nul");
        let hook = serde_json::json!([{ "hooks": [{ "command": slow }] }]);
        let settings = dir.write("s.json", &serde_json::json!({ "hooks": { "Stop": hook } }).to_string());
        let script =
            dir.write("s.jsonl", "{\"hook\": \"SessionStart\"}\n{\"hook\": \"Stop\"}\n{\"exit\": 0}");
        let out = fixture(&dir, &script, &["--settings", &settings, "--session-id", &uuid_v4()]);
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(text.contains("hook Stop took") && text.contains(LOST), "{text}");
        assert!(!text.contains("SessionStart"), "{text}");
    }

    #[test]
    fn mistakes_name_their_line() {
        let dir = Folder::new();
        for (text, error) in [
            ("{\"wait\": 1}\n{broken", "line 2"),
            ("{\"dance\": 1}", "line 1"),
            ("{\"wait\": \"long\"}", "line 1"),
            ("{\"key\": {\"a\": \"nowhere\"}}", "nowhere"),
            ("{\"send\": \"nothing\"}", "nothing"),
            ("{\"label\": \"a\"}\n{\"key\": {\"enter\": \"a\"}}", "line 2"),
            ("{\"label\": \"a\"}\n{\"label\": \"a\"}", "line 2"),
        ] {
            let out = run(&dir, &dir.write("bad.jsonl", text), &["--session-id", &uuid_v4()]);
            assert_eq!(out.status.code(), Some(2), "{text}: {out:?}");
            assert!(String::from_utf8_lossy(&out.stderr).contains(error), "{text}: {out:?}");
        }
        let out = run(&dir, "no-such-script", &["--session-id", &uuid_v4()]);
        assert_eq!(out.status.code(), Some(2));
    }
}
