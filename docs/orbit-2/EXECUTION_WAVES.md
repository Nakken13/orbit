# Execution waves

88 tasks in 36 batches. Durations below are relative units computed from task sizes (S 1, M 2, L 4, XL 6), not hours. The dependency graph lives in the `Blocked by:` lines of the task files.

## Before the first launch

1. Commit this folder, `CLAUDE.md`, `AGENTS.md`, `PRODUCT.md`, `CONTRIBUTING.md` and `SECURITY.md` on `main`. Each batch works in a worktree created from `main`; without that commit the tasks' references are missing there.
2. `crew/` is ignored by Git, so it stays in the main checkout only. Start sessions from there.

## How to launch

Crew chooses the task; no command takes a task name.

| Command | Use |
|---|---|
| `/crew-start` | In a new Claude Code session: takes the first launchable task in batch order, creates or reuses the batch's worktree, works, then closes |
| `/crew-count` | How many sessions can run now, and on which batches |
| `/crew-status` | What runs, what is finished, what is waiting |
| `/crew-close-task` | Closure, called at the end of `/crew-start` |

Set the model and effort written in the task before starting (`/model`, `/effort`). Crew has no field for priority, epic, size or model: they are in the task text, and the order of batches in `crew/CLAUDE_BATCH.md` gives the priority.

## How many sessions

| Sessions | Total units | Comment |
|---|---|---|
| 1 | 220 | sum of the work |
| 2 | about 118 | good plan when the owner uses the computer |
| 3 | about 87 | **recommended** |
| 4 | about 75 | 14% shorter than 3, but more builds and conflicts on 8 threads; only for engine and documentation work |

The critical path to the release is 53 units, so more than 4 sessions bring almost nothing.

## Critical path

`e01-persistence-migrations` > `e01-app-module-split` > `e01-shortcut-contexts` > `e02-design-tokens` > `e02-control-states` > `e03-camera-history` > `e08-object-editing` > `e08-notes`, then:

- to milestone 1 (34 units): `e02-contextual-toolbar` > `e02-compact-scaling` > `e01-gate-core`
- to the release (53 units): `e08-checklists` > `e08-markdown-documents` > `e08-snippets-links` > `e08-session-notes` > `e13-connectors` > `e13-dependencies` > `e13-handoff` > `e01-gate-workspace` > `e18-user-guide` > `e18-packaging` > `e01-gate-release`

`e02-shell-prototypes` needs an answer from the owner and holds `e02-design-tokens`: start it at once.

## Waves for 2 to 4 sessions

| Wave | Lane 1 | Lane 2 | Lane 3 | Optional lane 4 |
|---|---|---|---|---|
| 1 Safe base | persistence: migrations | lifecycle: 3 tasks | design-lab, then gallery | release: CI; perf harness |
| Pause | `e17-baseline-budgets` alone, before the interface changes | | | |
| 2 Foundation | foundation: split, shortcuts, tokens, controls | persistence: object model (after the split) | git-core, local-stores | usage-core |
| 3 Core | canvas-input | card, then mission | session, shell layout, feedback | terminal-core |
| 4 Core, second half | composer | restore, notes (`e08-notes`) | shell: toolbar, compact, focus | feedback: onboarding |
| Gate 1 | `e01-gate-core` alone, then `e06-live-claude-validation` with the owner | | | |
| 5 Knowledge | notes: rest | prompts, palette | git-ui, usage-ui | images |
| 6 Continuity and links | links, handoff | timeline-ui, resources | files, crew-view | accessibility, licenses |
| Gate 2 | `e01-gate-workspace` alone; `e17-content-benches` and `e17-soak` alone | | | |
| 7 Release | docs | packaging | optional: kanban, web study | |
| Gate 3 | `e01-gate-release` alone | | | |

The waves are advice; `/crew-start` follows batch order and dependencies, and may start a P1 engine task early when P0 work is waiting. Gate 1 can be reached sooner by keeping P1 sessions for later.

**With 1 or 2 sessions**: follow lanes 1 and 2 of each wave, then lane 3. The first session keeps the critical path; the second takes lifecycle, design-lab, gallery, perf, then card, session, shell, mission. Do not start P1 batches before gate 1.

## Never together

| Shared resource | Tasks |
|---|---|
| All of `src/app/` | The four tasks of `foundation` with any other work in `src/app/` (dependencies prevent it) |
| Saved data | `e01-persistence-migrations`, `e08-object-model`, `e07-workspace-templates`, `e12-crash-recovery`, `e08-image-objects`, `e13-connectors`, `e03-group-frames`, `e08-session-notes` |
| Terminal input | `e01-shortcut-contexts`, `e08-object-editing`, `e03-keyboard-navigation`, `e03-peek`, `e06-intervention-mode`, `e09-terminal-insertion`, `e08-drop-paste`, `e02-accessibility` |
| Rendering | `e01-app-module-split`, `e02-design-tokens`, `e02-control-states`, `e05-effective-size-detail`, `e04-card-header`, `e05-overview-cards`, `e05-preview-excerpt`, `e17-render-hotspots` |
| Hook bridge | `e06-lifecycle-audit`, `e06-event-fixtures`, `e06-activity-events` |
| Ending processes | `e04-session-actions`, `e07-launch-queue`, `e12-crash-recovery`, `e17-soak` |
| New Cargo dependencies | `e08-markdown-documents`, `e08-image-objects`, `e08-drop-paste`, `e14-file-preview`, `e15-web-preview-tile`, `e02-accessibility` |
| The whole machine | `e17-baseline-budgets`, `e17-content-benches`, `e17-soak`, the three gates |

Crew prevents only overlapping zones. It does not know the rows about saved data, terminal input, rendering, processes, dependencies or the machine: check `/crew-status` before starting one of these tasks. When two are proposed together, start one and give the other session something else.

## Wiring files

A few files get one or two lines from many tasks (`ARCHITECTURE_PLAN.md` § Module map, marked W). They are in no zone. Put those lines in a separate last commit. At closure Crew rebases the batch on `main`; a conflict stops it without loss and lists the files, and both sides are normally kept.

## Computer load

- Builds: one at a time through `python ~/.claude/heavy.py`, in the background. Targeted tests do not need it.
- Keep a separate `target` folder per worktree. A shared one would mix `orbit-fixture.exe` from several branches and make tests lie. A release and debug build takes several GB per worktree: `/crew-close-task` removes the worktree at the end of a batch.
- Close the sessions of finished batches: each Claude Code session uses memory too.
- Never touch the owner's own running `orbit.exe`; tests use `ORBIT_DATA_DIR`.

## Checks

| When | What |
|---|---|
| During a task | `cargo check`, the task's `Verification:` command, format |
| End of a batch | clippy, tests of the areas touched, gallery scenes touched |
| At once, not later | saved-data migration, terminal input, ending processes, hook pipe, permissions, data loss, concurrency |
| Gate | format, clippy, all tests, release build, image comparison, benches, scenarios; package at gate 3 |

| Gate | Opens |
|---|---|
| 1 `e01-gate-core` | daily use by the owner; P1 work on the canvas |
| 2 `e01-gate-workspace` | documentation, packaging; saved format frozen |
| 3 `e01-gate-release` | the owner's decision to publish |

## Models and effort

| Work | Model | Tasks |
|---|---|---|
| Hard input, rendering or concurrency | Opus XHigh | 6 |
| Architecture, saved data, new interface areas | Opus High | 57 |
| Well-defined features and tests | Sonnet High | 19 |
| Measurement runs, documentation | Sonnet Medium | 5 |
| Mechanical files | Haiku Medium | 1 |

To save tokens: read the task, the named section of the specification and the files of the zone; not all of `docs/orbit-2/`.

## Decisions needed from the owner

| Decision | Blocks |
|---|---|
| Shell direction, keyboard owner sign, Error color | `e02-design-tokens` |
| Quiet time for the baseline | `e17-render-hotspots`, gate 1 |
| Preview key and default shortcuts | `e03-peek` |
| Reading usage from transcripts, with consent | `e11-usage-reader` |
| Embedded web preview or not | `e15-web-preview-tile` |
| Permission to push, for CI | first CI run |
| Private contact for security reports | `e18-community-files` |
| Installer form, and signing or not | `e18-packaging` |
| 20 manual checks with real Claude Code | `e06-live-claude-validation` |
