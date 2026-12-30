# Claude Code events

Decision for every event of the [hook reference](https://code.claude.com/docs/en/hooks), read on 2026-12-23 with Claude Code 2.1.357 installed. A test keeps the `used` rows equal to the list in `hooks.rs`.

Each subscribed event starts one `orbit-hook` process, so an event is used only when it changes a state shown to the user.

**used**: registered. **useful**: could serve a planned task, not registered yet. **ignored**: on purpose. **never**: registering it would change what Claude Code does.

| Event | Decision | Why |
|---|---|---|
| `SessionStart` | used | Ready. `source`: `compact` changes nothing, `fork` is `/branch` or a `/fork` background copy, followed from its first prompt, a second `startup` is a background session |
| `UserPromptSubmit` | used | Working. Also sent for scheduled prompts and background subagents reporting back |
| `PreToolUse` | used | Working, and the question dialog (`AskUserQuestion`) |
| `PermissionRequest` | used | Permission needed, at once. Has no `tool_use_id` |
| `PermissionDenied` | used | Auto mode refused; the turn continues. Not sent when a person refuses |
| `PostToolUse` | used | Settles a call and its request |
| `PostToolUseFailure` | used | Same. A failed tool is not an error state |
| `PostToolBatch` | used | Settles calls refused by a person, which send no other event |
| `Notification` | used | See below |
| `Elicitation` | used | An MCP server asks for input |
| `ElicitationResult` | used | Answered |
| `SubagentStart` | used | Count of subagents |
| `SubagentStop` | used | Same; ends requests of that subagent. Also sent for internal agents Orbit never saw start |
| `Stop` | used | Response finished, or still Working when `background_tasks` lists agents |
| `StopFailure` | used | Error or limit, from `error` |
| `Interrupt` | used | Ready. Needs 2.1.335; before that `idle_prompt` recovers |
| `SessionEnd` | used | Disconnected, or Starting for `clear` and `resume` |
| `ConfigChange` | used | Settings files only. The settings are read again: hooks may have just been turned off |
| `PostModelSwitch` | ignored | The next tool call or `Stop` gives the model. Until then the former one is shown |
| `PreCompact` | ignored | No event says that a compaction failed, so a Compacting state could stay forever |
| `PostCompact` | ignored | `SessionStart` with `compact` already reports it, without the summary text |
| `CwdChanged` | ignored | Carries only paths, which never cross the pipe. A card shows its launch folder |
| `DirectoryAdded` | ignored | Same |
| `FileChanged` | ignored | Same; needs a watch list |
| `TaskCreated` | ignored | Claude's own task list is text, not a session state |
| `TaskCompleted` | ignored | Same |
| `TeammateIdle` | ignored | Teammates already report as subagents |
| `UserPromptExpansion` | ignored | `UserPromptSubmit` is enough |
| `PreSkillShellCommand` | ignored | No state change |
| `MessageDisplay` | ignored | Conversation text, sent often |
| `InstructionsLoaded` | ignored | No state change |
| `Setup` | ignored | Not sent in interactive sessions |
| `WorktreeCreate` | never | Replaces Git: a hook that prints no path makes worktree creation fail |
| `WorktreeRemove` | never | Exit 0 means the hook removed the folder; nobody would |
| `PreModelSwitch` | never | A hook that times out blocks the switch |

## Notifications

| Type | Decision |
|---|---|
| `permission_prompt` | used: a prompt is on screen, about 6 s after the last key. The only signal for a sandboxed network request |
| `idle_prompt` | used: recovers a missing end of turn, about 60 s later |
| `elicitation_dialog`, `elicitation_url_dialog`, `elicitation_complete`, `elicitation_response` | used |
| `agent_needs_input` | used: input requested. May concern another background session |
| `quota_auto_resume_fired`, `quota_auto_resume_stale`, `quota_auto_resume_disabled` | used, from 2.1.234 |
| `agent_completed` | ignored: another session |
| `auth_success`, `auth_storage_failure`, `plugin_notification` | ignored: no state change |

## Fields

| Field | Decision |
|---|---|
| `session_id`, `hook_event_name`, `agent_id`, `tool_name`, `tool_use_id`, `notification_type`, `source` | used |
| `error` of `StopFailure`, `reason` of `SessionEnd` and `Interrupt` | used. Elsewhere these names hold free text and are dropped |
| `background_tasks` | used: number of agents only |
| `model` (text), `effort.level` | used, from `SessionStart`, tool events and `Stop` only. `model` needs 2.1.345, except in `SessionStart` where it is optional. Of a cloud provider's `arn:` identifier only the end is kept, because it starts with the account. Any other name with a slash is dropped: it could be a file. In a subagent they describe the subagent, so they are not shown |
| `context_window.context_window_size` | useful for E11, from 2.1.345. The size of the window, not its use: no event reports current context use |
| `context_tokens`, `estimated_cache_write_usd` of `SessionStart` | useful for E11, from 2.1.251, only on `resume` and `fork` |
| `session_crons`, `duration_ms`, `is_interrupt`, `via`, `prompt_id`, `permission_mode`, `agent_type` | ignored: no state needs them |
| `stop_hook_active`, `mcp_server`, `tool_calls`, `permission_suggestions`, `session_title`, `seconds_since_last_response`, `prompt_cache_likely_expired` | ignored: no state needs them, and some hold tool input or text |
| `cwd`, `transcript_path`, `scratchpad_dir`, `prompt`, `message`, `tool_input`, `tool_response`, `last_assistant_message`, `error_details`, any other text or path | never leave the hook process |

## Activity and event feed

`activity.rs` gives a word to each tool name. The activity in `Snapshot::detail` is the last call of the main conversation that is still running. It is empty between two calls, while a request is open, for tools that wait for the user, and after 10 minutes without any event, because the end of the call was then probably lost. A call that asked for permission is never shown as running, even after the answer: the same key can mean yes or no, and Claude Code reports nothing until the call ends. A change of activity alone is drawn within a second, any other at once.

`feed.rs` keeps the last 1024 events of all sessions. Each reader has its own position and learns how many events it lost; hooks never wait for readers. Nothing reads it yet. Events about one request carry the same `request` value. A request answered with the keyboard is told resolved at the key press, as inferred, and usually again when Claude Code reports it. `SessionStarted`, `SignalLost` (hooks turned off) and `Exited` end every open request without telling how. A turn that goes on with background agents, or whose end was only known from `idle_prompt`, has no `ResponseFinished`. `Exited` comes from `SessionEnd`, from closing or restarting the terminal, or from `Hub::exited` when a program ends without a word. The interface does not call it yet, so a crash is only told when its terminal is closed or restarted. It is told again when anything but a tool call came after it or carried a later time, so a request accepted after `SessionEnd` has an end too.

Read events in the order of the feed, not by `at`. That is the clock of Windows when the hook started, or when Orbit noticed a key press, a change of settings or the end of a program, and it goes back when the clock is set back. An event up to 2 s older than the newest one was overtaken: it cannot undo a newer state of the main conversation, but a request of a subagent still opens. An older one means that the clock was set back, and everything known until then counts as earlier. An event without a time moves nothing; its request is shown while a turn runs. Two limits: a step back is not recognized while the times it gives are within 2 s of the newest one, and a hook overtaken while the clock jumps forward looks like a step back.

## Hooks turned off

`policy.rs` reads, highest first: `HKLM\SOFTWARE\Policies\ClaudeCode`, `%ProgramFiles%\ClaudeCode\managed-settings.json` and `managed-settings.d`, the same key under `HKCU`, then `settings.local.json` and `settings.json` of the project and `settings.json` of the user. `disableAllHooks` or `allowManagedHooksOnly` make the session Unknown with the reason, at launch or 1.5 s after `ConfigChange`. An event that arrives anyway proves the reading wrong and wins.

Not visible from here: policies sent by a server or computed by `policyHelper`, registry policies changed while a session runs, and project settings of a folder reached with `/cd`. With no event for 12 s after launch the session becomes Unknown. Sources: [settings precedence](https://code.claude.com/docs/en/settings#settings-precedence), [managed sources](https://code.claude.com/docs/en/managed-settings#how-claude-code-combines-managed-sources), [`allowManagedHooksOnly`](https://code.claude.com/docs/en/settings-reference#allowmanagedhooksonly).
