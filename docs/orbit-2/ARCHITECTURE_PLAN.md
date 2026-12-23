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
| Status line command | Official; context use, limits, estimated cost | One command only: passing ours would probably replace the user's |
| OpenTelemetry | Official counters per session | Needs a local listener, which the README excludes |
| Hooks | Already present | No token counts per turn. `SessionStart` gives `context_tokens` on resume and fork only |

First hypothesis: numbers from transcripts, with consent, called best effort. `e11-usage-source` decides.

Decision: none yet.

## Unverified facts

Reported by documentation reading or deduced; to be settled by the task named.

| Fact | Task |
|---|---|
| A `/fork` or background session reports to the terminal that started it | `e06-live-claude-validation` |
| `/compact` and a prompt refused by another hook send an event that ends the turn | `e06-live-claude-validation` |
| A status line given by `--settings` replaces the user's | `e11-usage-source` |
| Multi-line paste into Claude Code does not submit with bracketed paste; large pastes are shown shortened | `e09-terminal-insertion`, `e06-live-claude-validation` |
| Holding Ctrl+Shift has no effect in terminal programs, but may change the Windows layout | `e03-peek` |
| Hosted Windows machines can run the OpenGL and ConPTY tests | `e18-windows-ci` |
| WebView2 over an OpenGL window: order, clipping, focus | `e15-webview-feasibility` |

Settled by the documentation on 2026-12-23 (`src/claude/EVENTS.md`):

- Permission requests carry no `tool_use_id`.
- `model` and `context_window` are common fields from 2.1.345, `effort` is an object with a `level`. `context_window` gives the size of the window, not its use.

## Compatibility

`orbit.exe` and `orbit-hook.exe` are always shipped together. Claude Code versions from 2.1.200 stay supported; older ones run as plain terminals. Aliases and free text for models, no fixed list. An older 2.x build must open newer 2.x data without losing objects; version 1 refuses version 2 data and leaves it untouched.
