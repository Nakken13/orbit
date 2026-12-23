# Product audit

State of Orbit 0.1.0 at commit `c2dbf39`, 2026-12-23. Based on reading the code, 23 native screenshots with fixture data, and the existing documents. The full table of requested capabilities and their state today is in `TASK_INDEX.md` § Traceability.

## What Orbit is today

A native Windows program (Rust, egui, OpenGL) that places many terminals on a zoomable canvas and shows which Claude Code session needs the user. About 15 000 lines, no account, no network listener, no telemetry.

## Strengths to preserve

| Strength | Evidence |
|---|---|
| Session states come from hooks, never from terminal text, and inferred states are marked | `src/claude/state.rs`, 20+ tests |
| Hooks are added per session through `--settings`; user files are not edited | `src/claude/hooks.rs`, decision 4 |
| Prompts, tool input and output never leave the hook process, and a test enforces it | `src/claude/bridge.rs` |
| Low memory: 80 MB empty, 164 MB with 10 terminals, 213 MB with 20 | `PERFORMANCE.md` |
| Idle window draws nothing except the load bar | `ARCHITECTURE.md` § Flow |
| Zoom never resizes a program | decision 6 |
| Repositories are untrusted; Git runs only with harmless configuration | `src/git.rs` |
| One keyboard owner at a time | `src/app/keyboard.rs` |
| Restrained dark design, readable text contrast | `src/theme.rs`, decision 9 |
| Screenshots and benches without real sessions | `examples/gallery.rs`, `examples/bench.rs` |

## Weaknesses

| Weakness | Consequence | Task |
|---|---|---|
| Changing the saved format would discard user data: `load_file` passes a migration that always fails | Blocks every new object kind | `e01-persistence-migrations` |
| A file that cannot be read is treated as absent, then overwritten | Possible data loss | `e01-persistence-migrations` |
| Four large files hold the whole interface | Sessions cannot work in parallel | `e01-app-module-split` |
| The canvas holds only terminals and groups | No notes, images, links | `e08-object-model` |
| The tracker knows the running tool but does not show it; no event is kept | Overview says Working, not on what | `e06-activity-events`, `e12-event-store` |
| Templates and `reopen_sessions` start everything at once | Laptop overload | `e07-launch-queue` |
| The load bar shows the computer, not Orbit's share | The heavy session cannot be found | `e11-resource-center` |
| The shared-folder icon is nearly always on | The warning is ignored | `e10-tree-conflicts` |
| One notice at a time; template deletion asks nothing | Lost messages, accidental loss | `e02-feedback-surfaces` |
| Performance measured on a saturated computer only | 60 images per second and delay unknown | `e17-baseline-budgets` |
| No CI, installer, signature or screen reader support | Harder to trust and adopt | `e18-*`, `e02-accessibility` |

## Capabilities that need no work

Color tokens, zoom at pointer, pan, marquee, multiple selection, minimap, adaptive grid, opening folder and VS Code, copying the path, clickable links in the browser, hidden terminals not drawn, single emulator per terminal, state machine, repository detection and trust check.

## Not verified in this audit

Real Claude Code sessions, notifications, input methods and AltGr, monitors with different scaling, runs longer than seconds, GPU memory. They are covered by `e06-live-claude-validation`, `e17-bench-harness` and `e17-soak`.
