//! Wire format between `orbit-hook` and Orbit.
//!
//! The bridge reduces a hook payload to the few fields that describe *lifecycle*. Prompts, tool
//! input, tool output, file paths and assistant messages never leave the hook process.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const ENV_PIPE: &str = "ORBIT_HOOK_PIPE";
pub const ENV_TERMINAL: &str = "ORBIT_TERMINAL_ID";
pub const ENV_TOKEN: &str = "ORBIT_HOOK_TOKEN";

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
