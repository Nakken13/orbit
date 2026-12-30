# Architecture plan

Changes to the design described in `ARCHITECTURE.md`, which stays the reference for what exists.

## Module map

Target after `e01-app-module-split`. **W** marks wiring files: declarations, one field or one call per feature. They belong to no batch.

```text
src/
  lib.rs W   settings.rs W   persist.rs   model.rs   geometry/{mod W,detail,arrange,snap}
  objects/{mod W, store, note, checklist, document, snippet, link, image, prompt_card, git_card, file_card, board, crew_card}
  claude/ terminal/ pty.rs platform/ git/ usage/          engines, no interface
  timeline.rs prompts.rs launch.rs recovery.rs assets.rs markdown.rs highlight.rs links.rs handoff.rs files.rs crew.rs
  app/
    mod.rs W        App, lifecycle, frame
    sessions.rs camera.rs edit.rs clipboard.rs keyboard.rs status.rs widgets.rs insert.rs drop.rs
    canvas/{mod W, card/, input/, frames, peek, links}
    chrome/{mod W, identity, attention, toolbar, minimap, monitor, marks, menus W, notices, empty}
    dialogs/{mod W, new_terminal, name, palette, settings W, diagnostics, find, paste, confirm, worktree}
    objects/{mod W, one file per kind}
    mission/ composer/ prompts/ git/ files/  restore.rs inspector.rs usage.rs resources.rs timeline.rs handoff.rs crew.rs
tests/{persistence/, ui/main.rs W + one module per area, scenarios/, terminal.rs, hooks.rs, git.rs}
examples/{gallery/main.rs W + scenes, bench/, design_lab.rs}
```

Other wiring files: `Cargo.toml`, `Cargo.lock`, `ARCHITECTURE.md`, `DECISIONS.md`.

## Shared rules

1. **Engines know nothing of the interface.** `app/` calls them; they answer through channels and the existing `Waker`.
2. **No blocking call in a frame**: files, Git, processes and decoding run on worker threads; the latest request wins; results are limited in size.
3. **Saved data**: one version bump (2) made by `e01-persistence-migrations` and `e08-object-model`. Later fields are additive with `#[serde(default)]`. Separate features use separate files: `prompts.json`, `usage.json`, `timeline/`, `assets/`. A schema change is tested with version 1 data the same day.
4. **Keyboard**: exactly one owner among active terminal, edited object, interface. Any new owner goes through `keyboard.rs`.
5. **Text to a terminal** goes through `insert.rs`, or the existing paste. No feature writes to a PTY directly, and none adds Enter.
6. **Privacy**: prompts, tool input, output, paths and file names never cross the hook pipe. Only what the user writes in an object is saved.
7. **Idle**: no timer without a visible need; use `request_repaint_after` for the next real change.
8. **Settings**: each feature declares its own block in its module, with one line in `settings.rs`.
9. **New dependency**: record size, build time, license and alternative in `DECISIONS.md`. Default features off.
10. **Wiring edits** are small, additive and in their own commit, so that a rebase conflict is trivial. If another batch holds the zone of a file you need, wait or leave the change to that batch and say so.
11. **Borrowed edits**: when a task adds something to a file of another batch (usage in the inspector, conflict sign in the header), do it only when `/crew-status` shows that batch inactive.

## Object model

`Workspace.objects: Vec<Object>`; `Object { id, rect, group, order, created, changed, content }`; `Content` is a tagged enum with one file per kind and an `Unknown` variant that keeps the raw JSON. Terminals stay in `sessions`. A small interface per kind covers painting at three levels, editing and search text. No general plugin system.

## Events

`Tracker` produces `Snapshot` (now, with activity) and typed events on a bounded channel. The timeline, Mission Control, dependencies and the intervention mode only read them.

## Token sources

| Source | For | Against |
|---|---|---|
| Session transcripts under `~/.claude/projects` | Exact token counts per message; works for past sessions; local | Undocumented format; contains conversation text that must not be kept; duplicates to remove; files up to 70 MB seen |
| Status line command | Official; context use, limits, estimated cost | One command only. The highest settings level wins, and `--settings` is above the user's files: ours would hide the user's. Nothing documented adds one beside it |
| OpenTelemetry | Official counters per session | `otlp` needs a local listener and `prometheus` opens a port to poll, which the README excludes; no exporter writes a file |
| Hooks | Already present | No token counts per turn. `context_tokens` comes only on resume, fork (`SessionStart`) and change of model (`PreModelSwitch`, `PostModelSwitch`) |

### Decision of 2026-12-30

**One source: the transcripts.** Read only, on this computer, off until the user turns it on, and called best effort: the [documentation](https://code.claude.com/docs/en/sessions) says that the format is internal and changes between versions. Not chosen: a status line that also starts the user's own, because Orbit would have to find it in their settings and repeat the trust rules of Claude Code.

The owner agreed the same day that Orbit may have this setting: the user turns it on, and it is off by default.

`examples/usage_probe.rs`, as it was in commit `cf576a5`, read the owner's transcripts, with their agreement: 1598 files, subagents included, 2.7 GB, versions 2.1.215 to 2.1.358, 38,827 answers. It printed counts, public model names and versions, never a text or a path. The probe now runs the reader of Orbit (`src/usage/`) in memory. On the same day both gave the same ten figures for 39,157 answers.

| Checked | Found | Rule of the reader |
|---|---|---|
| Streaming | 51,577 repeated lines, always with the same figures. Adding every line gives 2.8 times the output | One count per `message.id`, with its largest figures |
| `requestId` | Never two for one answer, but missing on 27 lines | Not part of the key |
| Side chains | 20% of answers, never in the same file as the main chain. Documented under `<session>/subagents/` | Counted apart, never part of the context |
| Answers in several files | 55, in 6 files, same figures, no `forkedFrom` on them. `/branch` copies the transcript, says the documentation; the cause of these was not looked for | Counted once over all files: in a main chain if it is in one, then in the oldest file |
| Resumed session | Documented: it continues its file, and two processes may write to one file. Not confirmed: no file had two sessions or two versions | Lines may come from two writers |
| Compaction | The 86 sizes written by Claude Code are all within 5% of the last main answer, 10 are equal | Context = input + output + cache read + cache creation of the last main answer, as the hook documentation defines `context_tokens`. Not available from `compact_boundary` to the next answer |
| Final figures | 4 answers without a reason to stop | Counted as they are |
| Cache figures | Never missing | If missing: Not available, not zero |
| Token counts elsewhere | On 29 results of tools, on no other line that is not an answer | Ignored. The documentation says that a subagent's result repeats its last request |
| Damage | 3 lines that are not JSON | Skipped, and their number shown. If the newest answers are refused, the format may have changed: Not available |

Also: `CLAUDE_CONFIG_DIR` moves the transcripts (`Locations::transcripts`). The parser's message is never shown, it quotes the text. The longest line had 3.7 MB; the reader skips those above 8 MB.

Reading time and private memory of that first probe, worst of 5 runs, development build, files already in the cache of Windows, machine in use: made-up file of 70 MB 0.24 s and 3.6 MB, largest real one (74 MB) 0.16 s and 4.6 MB. All files, one run: 5.2 s and 13.9 MB. A release build made before the last corrections took 0.12 s and 0.13 s for the two files. Not measured: a first read from disk.

The reader, on 2026-12-30, release build, files already in the cache of Windows, on the owner's computer without checking the other programs:

| Measured | Result | Limit |
|---|---|---|
| First read of a made-up file of 70 MB, 5 runs | 0.06 s, 3.7 MB of private memory at most | 30 MB |
| All the owner's files (2.7 GB), development build | 5 to 10 s, 15.5 MB at most | none |
| 15 active sessions with 4 finished subagents each, among 1500: one reading every 2 s (median of 30: 9.3 ms, worst 13.2 ms) and one save a minute (7 ms) | 0.48% of one processor, as elapsed time | 1% |
| Start with 1560 files and nothing new | 0.27 s on the thread of the reader | none |

To measure again: `cargo test --release --lib usage:: -- --ignored --nocapture`, and `usage_probe --make 70 <folder>` then `usage_probe <folder>`.

### What the transcripts cannot tell

| Not known | What the interface shows |
|---|---|
| What was billed | Nothing, and no word that suggests it |
| Subscription limits | Not available |
| Requests Claude Code makes for itself: compaction, prompt suggestions, session recap. The documentation says that they use tokens. No line or file name identifies them, so they are either missing or counted as ordinary answers | "May not include requests Claude Code makes in the background" beside every total |
| Transcripts that are gone (deleted 30 days after their last use by default), turned off, or on another computer. One long session can be much older than the others | "Transcripts still on this computer, oldest from <date>". Never "since" |
| Size of the context window | Tokens without a percentage, until a hook gives `context_window_size` (2.1.345). Never guessed from the model. The percentage differs from the one of Claude Code, which leaves out the output and may use the smaller auto-compact window |
| A format Orbit does not know, or no file | "Not available" and the reason. Never zero |

**API equivalent** is theoretical: the tokens of the counted answers at the public list price of the API, by model and by kind of token. It is not the user's bill, with a subscription or with an API key. Orbit has no price list and downloads none, so it is Not available for now; the price of cache creation also depends on its lifetime, which the reader does not keep.

Wording:

- Setting: "Count tokens from Claude Code transcripts". Below: "Orbit reads these files on this computer and keeps token counts with their time, model, project and session, never message text. Off by default."
- Totals: "Best effort. May not include requests Claude Code makes in the background."
- API equivalent: "What these tokens would cost at API list prices. Not your bill."
- Missing: "Not available: no transcript", "Not available: unknown transcript format".

## Unverified facts

Reported by documentation reading or deduced; to be settled by the task named.

| Fact | Task |
|---|---|
| A `/fork` or background session reports to the terminal that started it | `e06-live-claude-validation` |
| `/compact` and a prompt refused by another hook send an event that ends the turn | `e06-live-claude-validation` |
| Multi-line paste into Claude Code does not submit with bracketed paste; large pastes are shown shortened | `e09-terminal-insertion`, `e06-live-claude-validation` |
| Holding Ctrl+Shift has no effect in terminal programs, but may change the Windows layout | `e03-peek` |
| Hosted Windows machines can run the OpenGL and ConPTY tests | `e18-windows-ci` |
| WebView2 over an OpenGL window: order, clipping, focus | `e15-webview-feasibility` |

Settled by the documentation on 2026-12-23 (`src/claude/EVENTS.md`):

- Permission requests carry no `tool_use_id`.
- `model` and `context_window` are common fields from 2.1.345, `effort` is an object with a `level`. `context_window` gives the size of the window, not its use.

Settled by the documentation on 2026-12-30, not tried: a status line given by `--settings` replaces the user's, because the highest level wins ([settings](https://code.claude.com/docs/en/settings)). Only lists and hooks are said to merge.

## Compatibility

`orbit.exe` and `orbit-hook.exe` are always shipped together. Claude Code versions from 2.1.200 stay supported; older ones run as plain terminals. Aliases and free text for models, no fixed list. An older 2.x build must open newer 2.x data without losing objects; version 1 refuses version 2 data and leaves it untouched.
