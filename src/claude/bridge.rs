//! Wire format between `orbit-hook` and Orbit.
//!
//! The bridge reduces a hook payload to the few fields that describe *lifecycle*. Prompts, tool
//! input, tool output, file paths and assistant messages never leave the hook process.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const ENV_PIPE: &str = "ORBIT_HOOK_PIPE";
pub const ENV_TERMINAL: &str = "ORBIT_TERMINAL_ID";
pub const ENV_TOKEN: &str = "ORBIT_HOOK_TOKEN";

/// `orbit-hook` ends after this time, delivered or not, rather than delay Claude Code.
pub const LIFETIME: Duration = Duration::from_millis(700);
pub const MAX_MESSAGE: usize = 4096;
const MAX_FIELD: usize = 96;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HookEvent {
    pub terminal: String,
    pub token: String,
    /// Bridge start time in FILETIME ticks: the ordering key across concurrent hooks.
    pub at: u64,
    pub event: String,
    pub session: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_use: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notification: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Background subagents or workflows that will wake the session again.
    pub background_agents: u32,
}

/// Where Orbit listens, as given to the programs of one terminal.
pub struct Destination {
    pipe: String,
    terminal: String,
    token: String,
}

impl Destination {
    /// `None` outside Orbit.
    pub fn from_env() -> Option<Self> {
        let env = |k| std::env::var(k).ok().filter(|v: &String| !v.is_empty());
        let to = Self { pipe: env(ENV_PIPE)?, terminal: env(ENV_TERMINAL)?, token: env(ENV_TOKEN)? };
        to.pipe.starts_with(r"\\.\pipe\orbit-").then_some(to)
    }

    /// Hands one event over and waits until Orbit has applied it. That wait has no limit of its own:
    /// `orbit-hook` bounds it with its lifetime.
    pub fn send(&self, event: HookEvent) -> Option<()> {
        let event = HookEvent { terminal: self.terminal.clone(), token: self.token.clone(), ..event };
        let message = serde_json::to_vec(&event).ok()?;
        let deadline = Instant::now() + Duration::from_millis(400);
        let mut file = loop {
            match std::fs::OpenOptions::new().read(true).write(true).open(&self.pipe) {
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
}

/// Extracts the lifecycle fields. `None` when the payload is not a usable hook event.
pub fn reduce(payload: &[u8]) -> Option<HookEvent> {
    let v: Value = serde_json::from_slice(payload).ok()?;
    let get = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| s.chars().filter(|c| !c.is_control()).take(MAX_FIELD).collect::<String>())
    };
    let background_agents = v.get("background_tasks").and_then(Value::as_array).map_or(0, |tasks| {
        tasks
            .iter()
            .filter_map(|t| t.get("type").and_then(Value::as_str))
            .filter(|t| matches!(*t, "subagent" | "workflow" | "teammate" | "cloud session"))
            .count() as u32
    });
    Some(HookEvent {
        event: get("hook_event_name")?,
        session: get("session_id")?,
        agent: get("agent_id"),
        tool: get("tool_name"),
        tool_use: get("tool_use_id"),
        notification: get("notification_type"),
        error: get("error")
            .filter(|_| v.get("hook_event_name").and_then(Value::as_str) == Some("StopFailure")),
        source: get("source"),
        reason: get("reason").filter(|_| {
            // PermissionDenied reasons may quote the command; only lifecycle reasons are enums.
            matches!(v.get("hook_event_name").and_then(Value::as_str), Some("SessionEnd" | "Interrupt"))
        }),
        background_agents,
        ..HookEvent::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_fields_never_cross_the_bridge() {
        let payload = br#"{"session_id":"s","hook_event_name":"PermissionRequest","cwd":"C:/secret/path",
            "transcript_path":"C:/secret/t.jsonl","tool_name":"Bash",
            "tool_input":{"command":"curl -H 'Authorization: hunter2'"},"prompt":"hunter2",
            "last_assistant_message":"hunter2","error":"hunter2","reason":"hunter2"}"#;
        let json = serde_json::to_string(&reduce(payload).unwrap()).unwrap();
        assert!(json.contains("Bash"));
        assert!(!json.contains("hunter2") && !json.contains("secret"), "{json}");
    }

    #[test]
    fn unknown_events_and_extra_fields_are_harmless() {
        let payload = br#"{"session_id":"s","hook_event_name":"EventOfTheFuture","prompt_id":"p",
            "model":"claude-opus-5-6","effort":{"level":"high"},"context_window":{"context_window_size":1},
            "source":{"kind":"new"},"tool_name":7,"file_path":"C:/secret/settings.json",
            "from_the_future":[{"a":null}]}"#;
        let event = reduce(payload).unwrap();
        let expected =
            HookEvent { event: "EventOfTheFuture".into(), session: "s".into(), ..Default::default() };
        assert_eq!(event, expected);
        // A newer bridge may send fields this Orbit does not know.
        let wire = br#"{"event":"Stop","session":"s","from_the_future":{"a":1}}"#;
        assert_eq!(serde_json::from_slice::<HookEvent>(wire).unwrap().event, "Stop");
    }

    #[test]
    fn malformed_payloads_are_ignored() {
        for bad in [&b""[..], b"{", b"[]", b"42", b"{\"session_id\":1}", b"\xff\xfe"] {
            assert_eq!(reduce(bad), None);
        }
    }

    #[test]
    fn counts_only_background_work_that_resumes_the_session() {
        let p = br#"{"session_id":"s","hook_event_name":"Stop","background_tasks":[
            {"type":"shell"},{"type":"subagent"},{"type":"monitor"},{"type":"workflow"}]}"#;
        assert_eq!(reduce(p).unwrap().background_agents, 2);
    }

    #[test]
    fn oversized_fields_are_bounded() {
        let p = format!(
            r#"{{"session_id":"s","hook_event_name":"PreToolUse","tool_name":"{}"}}"#,
            "x".repeat(100_000)
        );
        let e = reduce(p.as_bytes()).unwrap();
        assert!(serde_json::to_vec(&e).unwrap().len() < MAX_MESSAGE);
    }
}
