//! Discovery of the installed CLI and generation of the session-scoped launch configuration.

use std::ffi::OsString;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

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

/// Writes the settings file into Orbit's own runtime directory and returns its path.
pub fn write_settings(dir: &Path, bridge: &Path, version: Version) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("claude-hooks-{version}.json"));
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

pub struct Launch<'a> {
    pub settings: Option<&'a Path>,
    pub conversation: &'a Conversation,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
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
    for (flag, value) in [("--model", l.model), ("--effort", l.effort)] {
        if let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) {
            let valid = v.starts_with(|c: char| c.is_ascii_alphanumeric())
                && v.chars().all(|c| c.is_ascii_alphanumeric() || "-_.[]:/@".contains(c));
            if !valid {
                return Err(format!("Invalid value for {flag}"));
            }
            args.extend([flag.into(), v.into()]);
        }
    }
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
        let l = Launch { settings: None, conversation: &conv, model: Some("opus"), effort: Some("high") };
        let args = arguments(&l).unwrap();
        assert_eq!(args, ["--session-id", &id, "--model", "opus", "--effort", "high"]);
        for bad in ["--dangerously-skip-permissions", "a b", "x&calc", "\"q"] {
            let l = Launch { settings: None, conversation: &conv, model: Some(bad), effort: None };
            assert!(arguments(&l).is_err(), "{bad}");
        }
        let bad = Conversation::Resume("not-a-uuid".into());
        assert!(
            arguments(&Launch { settings: None, conversation: &bad, model: None, effort: None }).is_err()
        );
    }
}
