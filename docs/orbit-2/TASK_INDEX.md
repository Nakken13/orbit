# Task index

88 tasks registered in Crew Mates (`crew/TODO/`), in 36 batches: P0 40, P1 44, P2 4.
The task file is the source of truth; this page only helps to find it. `crew/` is ignored by Git and exists only in the main checkout.

Per epic: E01 6, E02 10, E03 6, E04 4, E05 3, E06 6, E07 3, E08 9, E09 4, E10 5, E11 4, E12 4, E13 3, E14 4, E15 2, E16 3, E17 5, E18 7.

Prefix = epic. Sizes: S, M, L, XL. Dependencies are those of the `Blocked by:` line; tasks of one batch also follow each other.

### persistence · Safe data upgrades and canvas objects

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e01-persistence-migrations` | Upgrade saved data without losing it | P0 | L | Opus High | - | K I |
| `e08-object-model` | Canvas object model beside terminals | P0 | L | Opus High | e01-app-module-split | D |

### lifecycle · Claude Code lifecycle

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e06-lifecycle-audit` | Check the event model against the current Claude Code | P0 | M | Opus High | - | B |
| `e06-event-fixtures` | Scripted multi-step sessions for tests | P0 | M | Sonnet High | e06-lifecycle-audit | B C G |
| `e06-activity-events` | Expose current activity and an event stream | P0 | L | Opus High | e06-event-fixtures | C G |

### foundation · Shared application foundation

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e01-app-module-split` | Split the window code along feature boundaries | P0 | L | Opus High | e01-persistence-migrations | - |
| `e01-shortcut-contexts` | Shortcut contexts, conflicts and room for new commands | P0 | M | Opus High | e01-app-module-split | K |
| `e02-design-tokens` | Type, spacing, radius, border and motion tokens | P0 | M | Opus High | e01-shortcut-contexts, e02-shell-prototypes | - |
| `e02-control-states` | One set of controls with complete states | P0 | L | Opus High | e02-design-tokens, e02-gallery-harness | - |

### design-lab · Native design exploration

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e02-shell-prototypes` | Render shell and card directions, then choose | P0 | M | Opus High | - | - |

### gallery · Screenshot harness

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e02-gallery-harness` | Cover missing states and compare images | P0 | M | Sonnet High | - | - |

### perf · Performance measurement

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e17-bench-harness` | Repeatable benchmarks with stored results | P0 | M | Opus High | - | H |
| `e17-baseline-budgets` | Measured baseline and regression budgets | P0 | S | Sonnet Medium | e17-bench-harness | - |
| `e17-content-benches` | Benchmarks for the new content | P1 | M | Sonnet High | e17-baseline-budgets, e08-notes, e08-image-objects, e10-changes-panel, e11-resource-center, e12-timeline-panel | - |
| `e17-soak` | Long runs and process cleanup | P1 | M | Opus High | e17-content-benches | I |

### release · Repository, CI and packaging

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e18-windows-ci` | Continuous checks on Windows | P0 | M | Sonnet High | - | - |
| `e18-community-files` | Contribution files and templates | P1 | S | Haiku Medium | e18-windows-ci | - |
| `e18-license-review` | Dependency licenses | P1 | S | Sonnet Medium | e18-community-files, e08-image-objects, e14-file-preview | - |
| `e18-packaging` | Version, package and release checklist | P1 | M | Opus High | e18-license-review, e18-user-guide | K |

### canvas-input · Canvas navigation and editing

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e03-camera-history` | Camera history, fit and transitions | P0 | M | Opus High | e02-control-states | B C |
| `e08-object-editing` | Select, move and edit any canvas object | P0 | XL | Opus XHigh | e03-camera-history, e08-object-model | D |
| `e03-keyboard-navigation` | Move between terminals by keyboard | P0 | M | Opus High | e08-object-editing | B |
| `e03-peek` | Look at another terminal without leaving yours | P0 | L | Opus High | e03-keyboard-navigation | C |
| `e03-layout-tools` | Equal spacing, better arrangements and guides | P1 | M | Sonnet High | e03-peek | - |
| `e03-group-frames` | Resizable groups and named frames | P1 | M | Sonnet High | e03-layout-tools | D |

### card · Terminal card and semantic zoom

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e05-effective-size-detail` | Choose the detail level from readable size | P0 | M | Opus High | e02-control-states | C |
| `e04-card-header` | Terminal header with progressive detail | P0 | L | Opus High | e05-effective-size-detail, e06-activity-events | C |
| `e05-overview-cards` | Overview that explains 15 sessions | P0 | M | Opus High | e04-card-header | C |
| `e05-preview-excerpt` | Readable preview with bounded cost | P0 | M | Opus High | e05-overview-cards | C |

### session · Session details and actions

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e04-inspector` | Session inspector | P0 | M | Opus High | e02-control-states, e06-activity-events | H |
| `e04-session-actions` | Restart, duplicate and close with confidence | P0 | M | Opus High | e04-inspector | I |

### shell · Window shell and contextual bars

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e02-shell-layout` | New shell arrangement | P0 | L | Opus High | e02-control-states, e03-camera-history | B C |
| `e02-contextual-toolbar` | Toolbar that follows the selection | P0 | M | Opus High | e02-shell-layout, e08-notes | D |
| `e02-compact-scaling` | Small windows and high display scaling | P0 | M | Sonnet High | e02-shell-layout | - |
| `e02-focus-mode` | Distraction-free mode | P1 | S | Sonnet Medium | e02-compact-scaling, e06-mission-control | - |

### feedback · Messages, confirmation and first run

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e02-feedback-surfaces` | Notices, confirmations and empty states | P0 | M | Sonnet High | e02-control-states | - |
| `e18-onboarding` | First launch to first Claude terminal | P1 | M | Opus High | e02-feedback-surfaces, e07-composer | - |

### terminal-core · Terminal engine

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e17-render-hotspots` | Correct measured rendering costs | P0 | M | Opus XHigh | e17-baseline-budgets, e02-control-states | - |
| `e04-terminal-search-scroll` | Better search and scrolling | P0 | M | Opus High | e17-render-hotspots | G |

### mission · Mission Control

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e06-mission-control` | Mission Control view | P0 | L | Opus High | e02-control-states, e06-activity-events, e03-camera-history | B C G |
| `e06-intervention-mode` | Handle interventions one after another | P0 | L | Opus XHigh | e06-mission-control | B |

### composer · Launching several sessions

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e07-launch-queue` | Staggered start with cancel and failures | P0 | M | Opus High | e02-control-states | A D |
| `e07-composer` | Claude composer | P0 | XL | Opus High | e07-launch-queue | D |
| `e07-workspace-templates` | Workspace templates | P0 | M | Opus High | e07-composer, e08-notes, e02-feedback-surfaces | D |

### restore · Reopening and recovery

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e12-restore-chooser` | Choose what to reopen | P0 | M | Opus High | e07-launch-queue | A |
| `e12-crash-recovery` | Recover after a crash | P0 | M | Opus High | e12-restore-chooser | I |

### notes · Notes and text objects

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e08-notes` | Text and sticky notes | P0 | M | Opus High | e08-object-editing | D |
| `e08-checklists` | Checklists | P1 | S | Sonnet High | e08-notes | D J |
| `e08-markdown-documents` | Markdown documents | P1 | L | Opus High | e08-checklists | F J |
| `e08-snippets-links` | Code snippets, links and file references | P1 | M | Sonnet High | e08-checklists | D J |
| `e08-session-notes` | Notes linked to sessions | P1 | M | Opus High | e08-markdown-documents, e08-snippets-links, e09-terminal-insertion | D F |

### gates · Integration and acceptance

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e01-gate-core` | Milestone 1: core experience | P0 | L | Opus High | e02-contextual-toolbar, e02-compact-scaling, e05-preview-excerpt, e03-peek, e04-session-actions, e04-terminal-search-scroll, e06-intervention-mode, e07-workspace-templates, e12-crash-recovery, e18-windows-ci | A B C I K |
| `e06-live-claude-validation` | Checks with the real Claude Code and a person | P0 | S | Sonnet High | e01-gate-core | B F |
| `e01-gate-workspace` | Milestone 2: workspace and knowledge | P1 | L | Opus High | e06-live-claude-validation, e03-group-frames, e02-accessibility, e08-drop-paste, e09-prompt-cards, e10-git-card, e11-usage-panel, e13-handoff, e14-file-preview, e16-crew-card, e18-onboarding | D E F G H J |
| `e01-gate-release` | Milestone 3: release candidate | P1 | M | Opus High | e01-gate-workspace, e17-soak, e18-packaging, e18-showcase | K |

### git-core · Git reading layer

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e10-git-queries` | Read-only changes, diff, log and branches | P1 | L | Opus High | - | D J |
| `e10-tree-conflicts` | Say precisely when sessions may collide | P1 | M | Opus High | e10-git-queries | E |

### local-stores · Timeline and prompt storage

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e12-event-store` | Local event history with retention | P1 | M | Opus High | e06-activity-events | G |
| `e09-prompt-store` | Prompt templates and variable filling | P1 | M | Sonnet High | - | F |

### usage-core · Token usage source

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e11-usage-source` | Decide where token figures may come from | P1 | M | Opus High | - | H |
| `e11-usage-reader` | Incremental local usage reader | P1 | L | Opus High | e11-usage-source | H |

### prompts · Prompt library

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e09-terminal-insertion` | Put text into a terminal without sending it | P1 | M | Opus XHigh | e02-control-states, e06-event-fixtures | F |
| `e09-prompt-library` | Prompt library panel | P1 | L | Opus High | e09-terminal-insertion, e09-prompt-store, e08-markdown-documents | F |
| `e09-prompt-cards` | Prompt cards on the canvas | P1 | M | Sonnet High | e09-prompt-library, e02-contextual-toolbar | F |

### images · Images and dropped files

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e08-image-objects` | Images with bounded memory | P1 | L | Opus High | e08-notes | J |
| `e08-drop-paste` | Drop files and paste from the clipboard | P1 | M | Opus High | e08-image-objects, e08-session-notes | J |

### palette · Command palette

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e03-command-palette` | Search everything, act in context | P1 | M | Sonnet High | e02-contextual-toolbar, e09-prompt-library, e08-session-notes | B C |

### git-ui · Git panels and worktrees

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e10-changes-panel` | Changes, diff and history | P1 | L | Opus High | e10-git-queries, e04-inspector | D J |
| `e10-worktrees-view` | Conflict warnings and worktrees | P1 | M | Opus High | e10-changes-panel, e10-tree-conflicts | E |
| `e10-git-card` | Git card on the canvas | P1 | S | Sonnet High | e10-worktrees-view | D |

### usage-ui · Usage display

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e11-usage-panel` | Honest usage and context display | P1 | L | Opus High | e11-usage-reader, e04-inspector | H |

### resources · Resource center

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e11-resource-center` | Orbit's own load against its children | P1 | M | Opus High | e02-shell-layout, e04-inspector | H |

### timeline-ui · Timeline

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e12-timeline-panel` | What happened while I was away | P1 | M | Opus High | e12-event-store, e02-shell-layout | G |

### links · Connections between sessions

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e13-connectors` | Connectors with a meaning | P1 | L | Opus High | e02-contextual-toolbar, e08-session-notes | D |
| `e13-dependencies` | Dependencies confirmed by the user | P1 | M | Opus High | e13-connectors, e06-mission-control | D |

### handoff · Manual handoff

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e13-handoff` | Prepare a handoff between two sessions | P1 | M | Opus High | e13-dependencies, e10-changes-panel, e09-prompt-library | D |

### files · Files

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e14-file-tree` | File tree of a project | P1 | M | Opus High | e02-control-states, e10-git-queries | J |
| `e14-file-preview` | Read-only preview and pinned files | P1 | L | Opus High | e14-file-tree, e08-markdown-documents, e08-image-objects | J |

### crew-view · Crew Mates in Orbit

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e16-crew-reader` | Read the state of Crew Mates | P1 | M | Opus High | e10-git-queries, e02-control-states | - |
| `e16-crew-panel` | Crew Mates panel | P1 | M | Sonnet High | e16-crew-reader, e04-inspector | - |
| `e16-crew-card` | Crew task beside its session | P1 | S | Sonnet High | e16-crew-panel, e08-session-notes | - |

### accessibility · Accessibility

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e02-accessibility` | Keyboard reach and screen readers | P1 | M | Opus High | e03-command-palette, e02-focus-mode, e06-intervention-mode | - |

### docs · User documentation

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e18-user-guide` | User guide | P1 | M | Sonnet Medium | e01-gate-workspace | - |
| `e18-showcase` | Images and demonstration plan | P1 | S | Sonnet Medium | e18-user-guide | - |

### kanban · Boards

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e14-boards` | Kanban board object | P2 | L | Sonnet High | e08-checklists, e02-contextual-toolbar | - |
| `e14-board-links` | Cards linked to sessions and projects | P2 | S | Sonnet High | e14-boards, e13-dependencies | - |

### web · Local web preview

| Task | Title | Prio | Size | Model | Waits for | Scenarios |
|---|---|---|---|---|---|---|
| `e15-webview-feasibility` | Measure whether an embedded preview is acceptable | P2 | M | Opus XHigh | e02-compact-scaling | J |
| `e15-web-preview-tile` | Optional localhost preview | P2 | L | Opus XHigh | e15-webview-feasibility, e08-snippets-links | J |

## Traceability

State today: sufficient (no task), refine, extend, partial, missing, uncertain. Ideas without a task are in `DEFERRED_IDEAS.md`.

| Epic | Capability | Today | Tasks |
|---|---|---|---|
| E01 | Saved-format upgrades, backups | partial | `e01-persistence-migrations` |
| E01 | Module boundaries for parallel work | extend | `e01-app-module-split` |
| E01 | Shortcut contexts and conflicts | extend | `e01-shortcut-contexts` |
| E01 | Milestone acceptance and compatibility | missing | `e01-gate-core`, `e01-gate-workspace`, `e01-gate-release` |
| E02 | Color tokens | sufficient | none needed |
| E02 | Type, spacing, radius, motion tokens; contrast | extend | `e02-design-tokens` |
| E02 | Design exploration with native renders | missing | `e02-shell-prototypes` |
| E02 | Control states, menus, inputs, reduced motion from Windows | refine | `e02-control-states` |
| E02 | Notices, confirmations, empty and error states | refine | `e02-feedback-surfaces` |
| E02 | Shell layout, status filters | refine | `e02-shell-layout` |
| E02 | Contextual toolbar | extend | `e02-contextual-toolbar` |
| E02 | Small windows and high DPI | refine | `e02-compact-scaling` |
| E02 | Distraction-free mode | missing | `e02-focus-mode` |
| E02 | Visual regression matrix | partial | `e02-gallery-harness` |
| E02 | Screen readers and full keyboard reach | uncertain | `e02-accessibility` |
| E03 | Zoom at pointer, pan, marquee, multi-selection, minimap | sufficient | none needed |
| E03 | Camera history, fit selection and group, transitions | partial | `e03-camera-history` |
| E03 | Hit testing and editing of mixed objects | extend | `e08-object-editing` |
| E03 | Keyboard navigation between objects | missing | `e03-keyboard-navigation` |
| E03 | Temporary terminal preview | missing | `e03-peek` |
| E03 | Guides, equal spacing, arrangements | partial | `e03-layout-tools` |
| E03 | Group resize, collapse, named frames | partial | `e03-group-frames` |
| E03 | Off-screen indicators | refine | `e02-shell-layout`, `e02-compact-scaling` |
| E03 | Contextual commands and search | extend | `e03-command-palette` |
| E03 | Layout undo and redo | extend | `e08-object-model` |
| E03 | Adaptive dot grid | sufficient | none needed |
| E04 | Header, badge, focus against selection, fast rename, bell | refine | `e04-card-header` |
| E04 | Inspector | partial | `e04-inspector` |
| E04 | Restart, resume, duplicate, close, clear ended | partial | `e04-session-actions` |
| E04 | Open folder, VS Code, copy path | sufficient | none needed |
| E04 | Terminal search and scrolling | refine | `e04-terminal-search-scroll` |
| E04 | Zoom independent from program size | sufficient | none needed |
| E05 | Detail by effective size, hysteresis | refine | `e05-effective-size-detail` |
| E05 | Overview cards | refine | `e05-overview-cards` |
| E05 | Preview excerpt with bounded cache | refine | `e05-preview-excerpt` |
| E05 | Culling, no hidden rendering, no second emulator | sufficient | none needed |
| E06 | Session states, reported or inferred | sufficient | none needed |
| E06 | Current lifecycle events and policies | refine | `e06-lifecycle-audit` |
| E06 | Activity and event stream | missing | `e06-activity-events` |
| E06 | Scripted fixtures | partial | `e06-event-fixtures` |
| E06 | Mission Control | partial | `e06-mission-control` |
| E06 | Intervention mode | missing | `e06-intervention-mode` |
| E06 | Real permissions and questions, by hand | missing | `e06-live-claude-validation` |
| E07 | Staggered launch, cancel, failures | missing | `e07-launch-queue` |
| E07 | Composer for several sessions | missing | `e07-composer` |
| E07 | Workspace templates, preview, example | partial | `e07-workspace-templates` |
| E08 | Object model, persistence, undo | missing | `e08-object-model` |
| E08 | Select, move, copy, group objects | extend | `e08-object-editing` |
| E08 | Plain text and sticky notes | missing | `e08-notes` |
| E08 | Checklists | missing | `e08-checklists` |
| E08 | Markdown documents | missing | `e08-markdown-documents` |
| E08 | Snippets, links, file references | missing | `e08-snippets-links` |
| E08 | Notes pinned to sessions, prepared for Claude | missing | `e08-session-notes` |
| E08 | Images, bounded decode and cache | missing | `e08-image-objects` |
| E08 | Drag and drop, clipboard image | missing | `e08-drop-paste` |
| E08 | Connectors, prompt cards | missing | `e13-connectors`, `e09-prompt-cards` |
| E08 | Object search | missing | `e03-command-palette` |
| E09 | Store, variables, import and export | missing | `e09-prompt-store` |
| E09 | Safe insertion without sending | partial | `e09-terminal-insertion` |
| E09 | Library, filling, preview | missing | `e09-prompt-library` |
| E09 | Prompt cards on terminals | missing | `e09-prompt-cards` |
| E10 | Repository, branch, worktree detection; safe execution | sufficient | none needed |
| E10 | Changed files, diff, commits, branches (read) | missing | `e10-git-queries` |
| E10 | Changes panel, copy branch | missing | `e10-changes-panel` |
| E10 | Conflict levels | partial | `e10-tree-conflicts` |
| E10 | Worktree view, creation, link to session | partial | `e10-worktrees-view` |
| E10 | Git card | missing | `e10-git-card` |
| E11 | Source of token figures | uncertain | `e11-usage-source` |
| E11 | Incremental reading | missing | `e11-usage-reader` |
| E11 | Usage, context, thresholds | missing | `e11-usage-panel` |
| E11 | Orbit, children, computer, heavy sessions | partial | `e11-resource-center` |
| E12 | Event history, retention, clear | missing | `e12-event-store` |
| E12 | Timeline view and return after absence | missing | `e12-timeline-panel` |
| E12 | Choice of sessions to reopen | partial | `e12-restore-chooser` |
| E12 | Crash recovery | partial | `e12-crash-recovery` |
| E13 | Semantic connections | missing | `e13-connectors` |
| E13 | Dependencies confirmed by the user | missing | `e13-dependencies` |
| E13 | Manual handoff document | missing | `e13-handoff` |
| E14 | File tree | missing | `e14-file-tree` |
| E14 | File, Markdown and code preview, pinned files | missing | `e14-file-preview` |
| E14 | Boards | missing | `e14-boards` |
| E14 | Cards linked to sessions | missing | `e14-board-links` |
| E15 | External browser for local links | sufficient | none needed |
| E15 | Embedded preview: measurement and decision | uncertain | `e15-webview-feasibility` |
| E15 | Embedded preview: optional build | uncertain | `e15-web-preview-tile` |
| E16 | Reading Crew Mates state | uncertain | `e16-crew-reader` |
| E16 | Crew panel | missing | `e16-crew-panel` |
| E16 | Task card beside a terminal | missing | `e16-crew-card` |
| E17 | Bench harness | extend | `e17-bench-harness` |
| E17 | Quiet-machine baseline and budgets | partial | `e17-baseline-budgets` |
| E17 | Measured rendering costs | refine | `e17-render-hotspots` |
| E17 | Cost of new content | missing | `e17-content-benches` |
| E17 | Long runs, cleanup | missing | `e17-soak` |
| E18 | Windows CI | missing | `e18-windows-ci` |
| E18 | Contribution files and templates | partial | `e18-community-files` |
| E18 | License review | missing | `e18-license-review` |
| E18 | Packaging, version, release checklist | partial | `e18-packaging` |
| E18 | First run | partial | `e18-onboarding` |
| E18 | User guide | partial | `e18-user-guide` |
| E18 | Gallery and demonstration plan | partial | `e18-showcase` |

## Scenarios

| Scenario | Tasks |
|---|---|
| A | e07-launch-queue, e12-restore-chooser, e01-gate-core |
| B | e06-lifecycle-audit, e06-event-fixtures, e02-shell-layout, e03-camera-history, e03-keyboard-navigation, e06-mission-control, e06-intervention-mode, e03-command-palette, e01-gate-core, e06-live-claude-validation |
| C | e06-event-fixtures, e06-activity-events, e02-shell-layout, e05-effective-size-detail, e04-card-header, e05-overview-cards, e05-preview-excerpt, e03-camera-history, e03-peek, e06-mission-control, e03-command-palette, e01-gate-core |
| D | e08-object-model, e10-git-queries, e02-contextual-toolbar, e08-object-editing, e03-group-frames, e07-launch-queue, e07-composer, e07-workspace-templates, e08-notes, e08-checklists, e08-snippets-links, e08-session-notes, e10-changes-panel, e10-git-card, e13-connectors, e13-dependencies, e13-handoff, e01-gate-workspace |
| E | e10-tree-conflicts, e10-worktrees-view, e01-gate-workspace |
| F | e09-prompt-store, e08-markdown-documents, e08-session-notes, e09-terminal-insertion, e09-prompt-library, e09-prompt-cards, e06-live-claude-validation, e01-gate-workspace |
| G | e06-event-fixtures, e06-activity-events, e12-event-store, e04-terminal-search-scroll, e06-mission-control, e12-timeline-panel, e01-gate-workspace |
| H | e11-usage-source, e11-usage-reader, e17-bench-harness, e04-inspector, e11-usage-panel, e11-resource-center, e01-gate-workspace |
| I | e01-persistence-migrations, e17-soak, e04-session-actions, e12-crash-recovery, e01-gate-core |
| J | e10-git-queries, e08-checklists, e08-markdown-documents, e08-snippets-links, e08-image-objects, e08-drop-paste, e10-changes-panel, e14-file-tree, e14-file-preview, e15-webview-feasibility, e15-web-preview-tile, e01-gate-workspace |
| K | e01-persistence-migrations, e01-shortcut-contexts, e18-packaging, e01-gate-core, e01-gate-release |
