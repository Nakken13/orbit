//! Discovery of the installed CLI and generation of the session-scoped launch configuration.

use std::ffi::OsString;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::platform::shell::is_safe_for_scripts;
use crate::platform::shell::{Resolved, resolve, resolve_in};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

pub fn parse_version(s: &str) -> Option<Version> {
    let mut n = s.split_whitespace().next()?.split('.').map(|p| p.parse().ok());
    Some(Version(n.next()??, n.next()??, n.next()??))
}

/// Oldest version whose documented hook set Orbit relies on (exec-form command hooks).
pub const MIN_INTEGRATED: Version = Version(2, 1, 200);

#[derive(Clone, Debug)]
pub struct Cli {
    pub launch: Resolved,
    pub version: Option<Version>,
}

impl Cli {
    /// Locates `claude` on PATH or in its default install folder. Runs `--version` only.
    pub fn discover(custom: Option<&str>) -> Option<Self> {
        let launch = match custom.filter(|c| !c.trim().is_empty()) {
            Some(path) => resolve(path.trim())?,
            None => resolve("claude").or_else(|| {
                let home = std::env::var_os("USERPROFILE")?;
                resolve_in("claude", Path::new(&home).join(r".local\bin").as_os_str())
            })?,
        };
        let version = query_version(&launch);
        Some(Self { launch, version })
    }

    pub fn integrated(&self) -> bool {
        self.version.is_some_and(|v| v >= MIN_INTEGRATED)
    }
}

fn query_version(launch: &Resolved) -> Option<Version> {
    let mut child = std::process::Command::new(&launch.program)
        .args(&launch.prefix)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(15);
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let mut s = String::new();
    io::Read::read_to_string(&mut child.stdout.take()?, &mut s).ok()?;
    parse_version(&s)
}

/// Events Orbit subscribes to, with the version that introduced the newer ones. `EVENTS.md` gives the
/// decision for every documented event, including those that must never be added here.
pub(super) const EVENTS: &[(&str, Version)] = &[
    ("SessionStart", Version(0, 0, 0)),
    ("UserPromptSubmit", Version(0, 0, 0)),
    ("PreToolUse", Version(0, 0, 0)),
    ("PostToolUse", Version(0, 0, 0)),
    ("PostToolUseFailure", Version(0, 0, 0)),
    ("PostToolBatch", Version(0, 0, 0)),
    ("PermissionRequest", Version(0, 0, 0)),
    ("PermissionDenied", Version(0, 0, 0)),
    ("Notification", Version(0, 0, 0)),
    ("Elicitation", Version(0, 0, 0)),
    ("ElicitationResult", Version(0, 0, 0)),
    ("SubagentStart", Version(0, 0, 0)),
    ("SubagentStop", Version(0, 0, 0)),
    ("Stop", Version(0, 0, 0)),
    ("StopFailure", Version(0, 0, 0)),
    ("SessionEnd", Version(0, 0, 0)),
    ("Interrupt", Version(2, 1, 335)),
    ("ConfigChange", Version(0, 0, 0)),
];

/// Settings files only: the event also reports edited skills, which say nothing about hooks.
const CONFIG_SOURCES: &str = "user_settings|project_settings|local_settings|policy_settings";

/// Settings passed through `--settings`. Hook lists merge with the user's own hooks, so nothing
/// the user configured is replaced or disabled.
pub fn settings_json(bridge: &Path, version: Version) -> Value {
    let mut handler = json!({
        "type": "command",
        "command": bridge.to_string_lossy(),
        "args": [],
        "timeout": 2,
    });
    if version >= Version(2, 1, 295) {
        // Explicit: a failing bridge must never block Claude.
        handler["onFailure"] = json!("continue");
    }
    let hooks: serde_json::Map<String, Value> = EVENTS
        .iter()
        .filter(|(_, since)| version >= *since)
        .map(|(name, _)| {
            let mut group = json!({ "hooks": [handler] });
            if *name == "ConfigChange" {
                group["matcher"] = json!(CONFIG_SOURCES);
            }
            ((*name).to_string(), json!([group]))
        })
        .collect();
    json!({ "hooks": hooks })
}

pub fn settings_path(dir: &Path, version: Version) -> PathBuf {
    dir.join(format!("claude-hooks-{version}.json"))
}

/// Writes the settings file into Orbit's own runtime directory and returns its path.
pub fn write_settings(dir: &Path, bridge: &Path, version: Version) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = settings_path(dir, version);
    let text = serde_json::to_string_pretty(&settings_json(bridge, version))?;
    if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
        return Ok(path);
    }
    crate::persist::write_atomic(&path, text.as_bytes())?;
    Ok(path)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conversation {
    /// Start a new conversation under an identifier chosen by Orbit.
    New(String),
    /// Resume a conversation whose identifier Orbit learned from Claude itself.
    Resume(String),
    /// Let Claude show its own conversation picker.
    Pick,
}

/// Names that `claude --model` documents. Each follows the newest model of its kind.
pub const MODELS: [(&str, &str); 9] = [
    ("default", "chosen by your account"),
    ("best", "the most capable"),
    ("fable", "Claude Fable"),
    ("opus", "Claude Opus"),
    ("sonnet", "Claude Sonnet"),
    ("haiku", "Claude Haiku"),
    ("opus[1m]", "Opus with a long context"),
    ("sonnet[1m]", "Sonnet with a long context"),
    ("opusplan", "Opus to plan, Sonnet to write"),
];
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

pub struct Launch<'a> {
    pub settings: Option<&'a Path>,
    pub conversation: &'a Conversation,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    /// Options of the user, see [`check_extra`].
    pub extra: &'a [String],
}

/// Refuses what would send a prompt or instructions, or contradict what Orbit passes itself.
///
/// Claude Code reads a word that belongs to no option as a prompt. Which options take a word is known for
/// those below only, so any other one must be written as `--option=value`.
pub fn check_extra(args: &[String]) -> Result<(), String> {
    // How many of the next words may belong to the option.
    let mut room = 0_usize;
    for a in args {
        // Harmless for a program, but Claude Code can be a script, and those are read by cmd.exe.
        if !is_safe_for_scripts(a) {
            return Err(format!("Arguments cannot contain \" % & | < > ^, as in {}", a.escape_debug()));
        }
        if !a.starts_with('-') {
            if room == 0 {
                return Err(format!(
                    "\"{a}\" would be sent as a prompt. Write options as --option=value, and text in Prompt"
                ));
            }
            room -= 1;
            continue;
        }
        let (name, value) = a.split_once('=').map_or((a.as_str(), None), |(name, v)| (name, Some(v)));
        let sends = (name.starts_with("--append-") || name.starts_with("--system-prompt"))
            && name != "--system-prompt-snapshot";
        if sends || SENDING.contains(&name) {
            return Err(format!("{name} would send text or run without this window"));
        }
        if OWN.contains(&name) {
            return Err(format!("{name} is set by Orbit"));
        }
        let short = !name.starts_with("--");
        if name == "--" || (short && (value.is_some() || !SHORT.contains(&name))) {
            return Err(format!("{a} is not an option that Orbit knows. Use its long name"));
        }
        room = match name {
            _ if value.is_some() => 0,
            n if ONE_VALUE.contains(&n) => 1,
            n if VALUES.contains(&n) => usize::MAX,
            _ => 0,
        };
    }
    Ok(())
}

const SENDING: &[&str] = &["-p", "--print", "--bg", "--background", "--cloud", "--remote"];
/// Those that Orbit passes, or that choose a conversation in its place.
const OWN: &[&str] = &[
    "--settings",
    "--session-id",
    "--resume",
    "-r",
    "--continue",
    "-c",
    "--fork-session",
    "--from-pr",
    "--teleport",
    "--model",
    "--effort",
];
const SHORT: &[&str] = &["-d", "-h", "-n", "-v", "-w"];
const ONE_VALUE: &[&str] = &[
    "--agent",
    "--agents",
    "--autocompact",
    "--debug",
    "-d",
    "--debug-file",
    "--fallback-model",
    "--name",
    "-n",
    "--permission-mode",
    "--plugin-dir",
    "--plugin-url",
    "--remote-control",
    "--setting-sources",
    "--system-prompt-snapshot",
    "--worktree",
    "-w",
];
const VALUES: &[&str] = &[
    "--add-dir",
    "--allowedTools",
    "--allowed-tools",
    "--betas",
    "--disallowedTools",
    "--disallowed-tools",
    "--mcp-config",
    "--tools",
];

/// Whether this can be the value of `--model` or `--effort`.
pub fn is_name(v: &str) -> bool {
    v.starts_with(|c: char| c.is_ascii_alphanumeric())
        && v.chars().all(|c| c.is_ascii_alphanumeric() || "-_.[]:/@".contains(c))
}

/// Options for the model and the effort, as far as they are chosen.
pub fn options<'a>(
    model: Option<&'a str>,
    effort: Option<&'a str>,
) -> impl Iterator<Item = (&'static str, &'a str)> {
    let all = [("--model", model), ("--effort", effort)];
    all.into_iter().filter_map(|(flag, v)| Some((flag, v.map(str::trim).filter(|v| !v.is_empty())?)))
}

/// CLI arguments. Every value is a separate argument and validated, never shell-interpolated.
pub fn arguments(l: &Launch) -> Result<Vec<OsString>, String> {
    let mut args: Vec<OsString> = Vec::new();
    if let Some(s) = l.settings {
        args.extend(["--settings".into(), s.as_os_str().to_owned()]);
    }
    match l.conversation {
        Conversation::New(id) | Conversation::Resume(id) if !crate::platform::is_uuid(id) => {
            return Err("Invalid conversation identifier".into());
        }
        Conversation::New(id) => args.extend(["--session-id".into(), id.into()]),
        Conversation::Resume(id) => args.extend(["--resume".into(), id.into()]),
        Conversation::Pick => args.push("--resume".into()),
    }
    for (flag, v) in options(l.model, l.effort) {
        if !is_name(v) {
            return Err(format!("Invalid value for {flag}"));
        }
        args.extend([flag.into(), v.into()]);
    }
    check_extra(l.extra)?;
    // Last, so that none of them takes an option of Orbit for its value.
    args.extend(l.extra.iter().map(Into::into));
    Ok(args)
}

/// Variables of an enclosing Claude session that must not leak into new terminals.
pub fn inherited_session_vars() -> Vec<String> {
    std::env::vars()
        .map(|(k, _)| k)
        .filter(|k| {
            matches!(
                k.as_str(),
                "CLAUDECODE"
                    | "CLAUDE_CODE_ENTRYPOINT"
                    | "CLAUDE_CODE_SESSION_ID"
                    | "CLAUDE_CODE_CHILD_SESSION"
                    | "CLAUDE_CODE_EXECPATH"
                    | "CLAUDE_CODE_SSE_PORT"
                    | "CLAUDE_CODE_TMPDIR"
                    | "CLAUDE_EFFORT"
                    | "CLAUDE_PROJECT_DIR"
                    | "AI_AGENT"
            ) || k.starts_with("ORBIT_")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse_and_compare() {
        assert_eq!(parse_version("2.1.356 (Claude Code)"), Some(Version(2, 1, 356)));
        assert_eq!(parse_version("garbage"), None);
        assert!(Version(2, 1, 356) > Version(2, 1, 335));
    }

    #[test]
    fn settings_only_contain_observing_hooks() {
        let s = settings_json(Path::new(r"C:\Program Files\Orbit\orbit-hook.exe"), Version(2, 1, 356));
        assert_eq!(s.as_object().unwrap().keys().collect::<Vec<_>>(), ["hooks"]);
        let hooks = s["hooks"].as_object().unwrap();
        assert!(hooks.contains_key("Interrupt") && hooks.contains_key("PermissionRequest"));
        for h in hooks.values() {
            assert_eq!(h[0]["hooks"][0]["onFailure"], "continue");
            assert_eq!(h[0]["hooks"][0]["args"], json!([]));
        }
        let old = settings_json(Path::new("x"), Version(2, 1, 210));
        assert!(old["hooks"].get("Interrupt").is_none());
        assert!(old["hooks"]["Stop"][0]["hooks"][0].get("onFailure").is_none());
    }

    #[test]
    fn hooks_that_change_what_claude_does_are_never_registered() {
        // A silent hook makes worktree creation fail, keeps a removed worktree on disk, and blocks
        // the model switch when it times out.
        for name in ["WorktreeCreate", "WorktreeRemove", "PreModelSwitch"] {
            assert!(!EVENTS.iter().any(|(n, _)| *n == name), "{name}");
        }
    }

    #[test]
    fn every_registered_event_is_documented_as_used() {
        let table = include_str!("EVENTS.md").split("## Notifications").next().unwrap();
        for (name, _) in EVENTS {
            assert!(table.contains(&format!("| `{name}` | used |")), "{name}");
        }
        assert_eq!(table.matches("` | used |").count(), EVENTS.len());
    }

    #[test]
    fn arguments_are_validated_and_never_dangerous() {
        let id = crate::platform::uuid_v4();
        let conv = Conversation::New(id.clone());
        let l = Launch {
            settings: None,
            conversation: &conv,
            model: Some("opus"),
            effort: Some("high"),
            extra: &[],
        };
        let args = arguments(&l).unwrap();
        assert_eq!(args, ["--session-id", &id, "--model", "opus", "--effort", "high"]);
        for bad in ["--dangerously-skip-permissions", "a b", "x&calc", "\"q"] {
            let l =
                Launch { settings: None, conversation: &conv, model: Some(bad), effort: None, extra: &[] };
            assert!(arguments(&l).is_err(), "{bad}");
        }
        let bad = Conversation::Resume("not-a-uuid".into());
        let l = Launch { settings: None, conversation: &bad, model: None, effort: None, extra: &[] };
        assert!(arguments(&l).is_err());
    }

    fn extra(args: &[&str]) -> Result<Vec<OsString>, String> {
        let conversation = Conversation::New("0f8fad5b-d9cb-469f-a165-70867728950e".into());
        let extra: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let l =
            Launch { settings: None, conversation: &conversation, model: None, effort: None, extra: &extra };
        arguments(&l)
    }

    #[test]
    fn options_of_the_user_come_last_and_unchanged() {
        for good in [
            &["--verbose"][..],
            &["--add-dir", r"C:\work\shared files", "../docs", "--permission-mode", "plan"],
            &["--allowedTools", "Bash(git *)", "Edit", "--ide"],
            &["--mcp-config=servers.json", "--debug", "hooks"],
            &["--option-of-a-later-version", "--another=value"],
        ] {
            let args = extra(good).unwrap();
            assert_eq!(args[..2], ["--session-id", "0f8fad5b-d9cb-469f-a165-70867728950e"]);
            assert_eq!(args[2..], *good);
        }
    }

    #[test]
    fn nothing_that_could_be_a_prompt_is_passed() {
        for prompt in [
            &["fix the login"][..],
            &["--verbose", "fix the login"],
            &["--permission-mode", "plan", "fix the login"],
            &["--option-of-a-later-version", "fix the login"],
            &["--add-dir=docs", "fix the login"],
            &["--", "fix the login"],
            &["-"],
            &[""],
            &["mcp"],
        ] {
            assert!(extra(prompt).is_err(), "{prompt:?}");
        }
    }

    #[test]
    fn options_that_send_or_contradict_orbit_are_refused_by_name() {
        for option in [
            "-p",
            "--print",
            "--append-system-prompt",
            "--append-system-prompt-file",
            "--system-prompt",
            "--system-prompt-file",
            "--append-subagent-system-prompt",
            "--bg",
            "--background",
            "--cloud",
            "--remote",
            "--settings",
            "--session-id",
            "--resume",
            "-r",
            "--continue",
            "-c",
            "--from-pr",
            "--teleport",
            "--model",
            "--effort",
        ] {
            for args in [vec![option.to_owned()], vec![format!("{option}=x")]] {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                let why = extra(&args).unwrap_err();
                assert!(why.contains(option), "{option}: {why}");
            }
        }
        // Several letters behind one dash would hide the one that prints.
        assert!(extra(&["-dp"]).is_err());
    }

    #[test]
    fn a_command_script_could_read_no_option_as_a_command() {
        assert!(check_extra(&["--fork-session".to_owned()]).is_err(), "it chooses a conversation");
        for bad in ["a&calc", "a|b", "a>b", "%PATH%", "a^b", "a\"b", "a\nb"] {
            assert!(extra(&["--add-dir", bad]).is_err(), "{bad}");
            assert!(extra(&[&format!("--add-dir={bad}")]).is_err(), "{bad}");
        }
    }
}
