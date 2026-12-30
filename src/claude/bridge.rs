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
    /// Model identifier, without the account of a cloud provider. Older bridges do not send it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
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
    let event = get("hook_event_name")?;
    // Elsewhere these names are not documented, so they could hold anything.
    let describes_model = matches!(
        event.as_str(),
        "SessionStart"
            | "PreToolUse"
            | "PermissionRequest"
            | "PermissionDenied"
            | "PostToolUse"
            | "PostToolUseFailure"
            | "PostToolBatch"
            | "Stop"
    );
    let model = v.get("model").filter(|_| describes_model).and_then(Value::as_str);
    let effort = v.get("effort").filter(|_| describes_model).and_then(|e| e.get("level")?.as_str());
    Some(HookEvent {
        event,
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
        model: model.and_then(|m| match m.strip_prefix("arn:") {
            // The account number of a cloud provider comes before the slash.
            Some(resource) => code(resource.rsplit_once('/')?.1),
            None => code(m),
        }),
        effort: effort.and_then(code),
        background_agents,
        ..HookEvent::default()
    })
}

/// Accepts an identifier, never a sentence or a path.
fn code(text: &str) -> Option<String> {
    let valid = |c: char| c.is_ascii_alphanumeric() || "-_.[]:@".contains(c);
    (!text.is_empty() && text.len() <= MAX_FIELD && text.chars().all(valid)).then(|| text.to_owned())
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

    /// A field added to the message does not compile here until it is written down, and then fails.
    #[test]
    fn the_message_has_no_other_field() {
        const ALLOWED: [&str; 15] = [
            "agent",
            "at",
            "background_agents",
            "effort",
            "error",
            "event",
            "model",
            "notification",
            "reason",
            "session",
            "source",
            "terminal",
            "token",
            "tool",
            "tool_use",
        ];
        let some = || Some("x".to_string());
        let full = HookEvent {
            terminal: "x".into(),
            token: "x".into(),
            at: 1,
            event: "x".into(),
            session: "x".into(),
            agent: some(),
            tool: some(),
            tool_use: some(),
            notification: some(),
            error: some(),
            source: some(),
            reason: some(),
            model: some(),
            effort: some(),
            background_agents: 1,
        };
        let sent = serde_json::to_value(&full).unwrap();
        assert_eq!(sent.as_object().unwrap().keys().collect::<Vec<_>>(), ALLOWED);
    }

    /// The fields of the hook reference, with a mark in those that hold text or paths.
    #[test]
    fn no_text_or_path_crosses_the_pipe_whatever_the_event() {
        let mark = "hunter2";
        let mut payload = serde_json::json!({
            "session_id": "s", "agent_id": "a", "tool_name": "Bash", "tool_use_id": "1",
            "notification_type": "idle_prompt", "source": "startup", "model": "claude-opus-5-6",
            "effort": { "level": "high", "note": mark },
            "background_tasks": [{ "type": "subagent", "description": mark, "command": mark }],
            "tool_input": { "command": mark, "file_path": mark }, "tool_response": { "stdout": mark },
            "tool_calls": [{ "tool_input": mark }], "permission_suggestions": [{ "rule": mark }],
        });
        for field in [
            "cwd",
            "transcript_path",
            "agent_transcript_path",
            "scratchpad_dir",
            "file_path",
            "prompt",
            "message",
            "title",
            "last_assistant_message",
            "error_details",
            "session_title",
            "mcp_server",
            "agent_type",
            "prompt_id",
            "permission_mode",
            "command",
            "output",
            "custom_instructions",
            "url",
            "requested_schema",
            "action",
            "content",
            "session_crons",
            "old_cwd",
            "new_cwd",
            "trigger",
            "task_subject",
        ] {
            payload[field] = mark.into();
        }
        for (event, _) in crate::claude::hooks::EVENTS {
            payload["hook_event_name"] = (*event).into();
            // Enumerations in the events that define them, free text everywhere else.
            payload["error"] = if *event == "StopFailure" { "rate_limit" } else { mark }.into();
            payload["reason"] =
                if matches!(*event, "SessionEnd" | "Interrupt") { "clear" } else { mark }.into();
            let sent = serde_json::to_value(reduce(payload.to_string().as_bytes()).unwrap()).unwrap();
            assert!(!sent.to_string().contains(mark), "{event}: {sent}");
        }
    }

    #[test]
    fn model_and_effort_come_from_the_events_that_define_them() {
        let read = |event: &str, fields: &str| {
            let p = format!(r#"{{"session_id":"s","hook_event_name":"{event}",{fields}}}"#);
            let e = reduce(p.as_bytes()).unwrap();
            (e.model, e.effort)
        };
        let both = r#""model":"claude-opus-4-6[1m]","effort":{"level":"xhigh"}"#;
        for event in ["PreToolUse", "PostToolUse", "PermissionRequest", "Stop", "SessionStart"] {
            assert_eq!(read(event, both), (Some("claude-opus-4-6[1m]".into()), Some("xhigh".into())));
        }
        for event in ["Notification", "UserPromptSubmit", "EventOfTheFuture"] {
            assert_eq!(read(event, both), (None, None), "{event}");
        }
        // An older or a later version may write them differently.
        for odd in [r#""model":{"id":"x"},"effort":"high""#, r#""model":7,"effort":{"level":3}"#, r#""x":1"#]
        {
            assert_eq!(read("Stop", odd), (None, None), "{odd}");
        }
    }

    #[test]
    fn a_model_name_never_carries_an_account_or_a_path() {
        let read = |model: &str| {
            let p = serde_json::json!({ "session_id": "s", "hook_event_name": "Stop", "model": model });
            reduce(p.to_string().as_bytes()).unwrap().model
        };
        let arn = "arn:aws:bedrock:us-east-1:123456789012:inference-profile/us.anthropic.claude-opus-5-v1:0";
        assert_eq!(read(arn).as_deref(), Some("us.anthropic.claude-opus-5-v1:0"));
        assert_eq!(read("claude-opus-5@20260101").as_deref(), Some("claude-opus-5@20260101"));
        for bad in [
            r"C:\secret\model",
            "D:/models/client-acme.gguf",
            "models/client-acme.gguf",
            "a sentence about a model",
            "",
            "/",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_older_bridge_still_reports() {
        let wire = br#"{"terminal":"t","token":"k","at":1,"event":"PreToolUse","session":"s","tool":"Read",
            "background_agents":0}"#;
        let e: HookEvent = serde_json::from_slice(wire).unwrap();
        assert_eq!((e.tool.as_deref(), e.model, e.effort), (Some("Read"), None, None));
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

    #[test]
    fn a_message_with_every_field_oversized_fits_the_pipe() {
        // Four bytes per character is the worst case, and only the first of these names is ASCII.
        let (ascii, wide) = ("x".repeat(500), "\u{1f680}".repeat(500));
        let p = serde_json::json!({
            "hook_event_name": "Stop", "session_id": wide, "agent_id": wide, "tool_name": wide,
            "tool_use_id": wide, "notification_type": wide, "source": wide, "error": wide,
            "reason": wide, "model": ascii, "effort": { "level": ascii },
        });
        let e = HookEvent {
            terminal: crate::platform::uuid_v4(),
            token: "f".repeat(32),
            at: u64::MAX,
            event: "\u{1f680}".repeat(MAX_FIELD),
            error: Some("\u{1f680}".repeat(MAX_FIELD)),
            ..reduce(p.to_string().as_bytes()).unwrap()
        };
        let size = serde_json::to_vec(&e).unwrap().len();
        assert!(size < MAX_MESSAGE, "{size}");
    }
}
