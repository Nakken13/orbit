//! What a session is doing, known only from the names of its tools.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActivityKind {
    Reading,
    Editing,
    /// A command.
    Running,
    Searching,
    /// Work given to subagents.
    Delegating,
    /// A tool Orbit has no word for, such as those of MCP servers.
    Other,
}

/// The call the main conversation is making now, always as reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    pub kind: ActivityKind,
    pub tool: String,
    /// Milliseconds on Orbit's clock.
    pub since_ms: u64,
}

impl ActivityKind {
    /// `None` for tools that only wait for the user.
    pub fn of(tool: &str) -> Option<Self> {
        Some(match tool {
            "" | "AskUserQuestion" | "ExitPlanMode" => return None,
            "Read" | "WebFetch" | "ReadMcpResourceTool" => Self::Reading,
            "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => Self::Editing,
            "Bash" | "PowerShell" | "Monitor" | "REPL" => Self::Running,
            "Grep" | "Glob" | "LSP" | "WebSearch" | "ToolSearch" => Self::Searching,
            // `Task` is the former name of `Agent`.
            "Agent" | "Task" | "Workflow" => Self::Delegating,
            _ => Self::Other,
        })
    }
}
