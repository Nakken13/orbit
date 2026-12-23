# UX audit

Method: 23 native captures by `examples/gallery.rs` with isolated data and scripted sessions, all viewed one by one. Sizes 1366x768, 1920x1080, 2560x1440 at 100%, plus 1093x614 at 125% and 1280x720 at 150%. Ten captures are kept in `screenshots/`; the others can be made again with the command in the README.

Not captured, because the gallery has no scene: hover, tooltips, context menus, notices, confirmations, find bar. `e02-gallery-harness` adds them. Findings about these come from reading the code and say so.

Keep: calm hierarchy, screen-space text in overview, state shown by icon, word and color, attention queue rows with reason and duration, dialogs with one clear main button, minimap colors.

## Findings

| Id | Image | Current behaviour | Impact | Recommendation | Area | Task |
|---|---|---|---|---|---|---|
| U01 | `four-1920`, `ten-2560` | At 74-80% zoom, header text is about 9-10 px and the terminal still counts as interactive | Hard to read, worse on large screens | Decide by readable size; keep header text at a minimum screen size | card | `e05-effective-size-detail`, `e04-card-header` |
| U02 | `overview-1920` | Cards at 17% have small text and unused space; Working has no duration and no activity | 15 sessions cannot be understood at a glance | Order content by need, use the free space, add activity | card | `e05-overview-cards` |
| U03 | `ten-2560`, `grouped-1366` | Permission and Error are two almost equal reds (contrast 1.08) | Cannot be told apart in the minimap | Separate by hue or shape | theme | `e02-design-tokens` |
| U04 | `four-150`, `permission-1920` | Minimap covers a card at 150%; minimap, load bar and toolbar cover terminals | Hidden content, including prompts | Compact rules, free area used by fit and focus | bars | `e02-compact-scaling` |
| U05 | `offscreen-1920` | Edge marks lie on terminal text, one on a permission question; no name or count | Covers what must be read; unclear target | Keep marks in a margin, group them, show the name on hover | bars | `e02-shell-layout`, `e02-compact-scaling` |
| U06 | `permission-1920` | Selection and keyboard owner share one grey ring; an alert border hides it | Typing into the wrong terminal | A distinct sign for the keyboard owner | card | `e04-card-header` |
| U07 | `collapsed-1920` | A collapsed group is about 98x27 px, name and counts pressed together | Group nearly invisible | Minimum screen size, most urgent state | frames | `e03-group-frames`, `e05-overview-cards` |
| U08 | all | The bar shows the whole computer (CPU 100%, RAM 84%) | Alarming and not actionable | Show Orbit, sessions and others apart | resources | `e11-resource-center` |
| U09 | scene `restore` | Every terminal says Not running with a full path; no overview of what can be resumed | 12 clicks each morning, or everything at once | Choice list by project | restore | `e12-restore-chooser` |
| U10 | scene `exited` | Exit code 3 has the same grey as a normal end | A failure goes unnoticed | Mark non-zero codes | card | `e04-card-header` |
| U11 | scene `new` | The folder field shows the start of the path and cuts the end | The useful part is hidden | Show the end, full path on hover | dialogs | `e02-control-states` |
| U12 | scene `settings` | A row is cut in half at the bottom; display, startup and Claude options are mixed | Looks broken, hard to scan | Titles for sections, clean end of scroll | dialogs | `e02-control-states` |
| U13 | scene `palette` | The field is narrower than the rows; sessions are not ordered by need | Untidy, slower | Align; order by need and recent use | palette | `e02-control-states`, `e03-command-palette` |
| U14 | `queue-1366` | The queue covers the middle of the canvas and has no filter or key hints | Fine for 6 entries, not for 15 | Mission Control; keep the queue as the quick view | mission | `e06-mission-control` |
| U15 | scene `empty` | One button; nothing about Claude Code | A missing or old version is found later | Show what was found | first run | `e18-onboarding` |
| U16 | `four-1920` | The grid is barely visible (1.3:1) | None: intended | Keep | - | - |
| U17 | `queue-1366` | Blocked means sign-in failed; Finished means a response ended | Finished can be read as task done | Error with cause; Response ready | labels | `e02-design-tokens` |
| U18 | scene `selected` | Six icons without labels | Must be tried or hovered | Label the main action, tooltips with shortcuts | toolbar | `e02-contextual-toolbar` |
| U19 | `grouped-1920` | Preview lines are cut at the right; blank prompt areas use the space | Less useful preview | Choose useful rows | card | `e05-preview-excerpt` |
| U20 | `grouped-1920` | Yellow shared-folder icon on 8 of 10 cards | Ignored warning | Levels, and only when action is useful | git | `e10-tree-conflicts`, `e10-worktrees-view` |
| U21 | `grouped-1920` | Fitting three groups in a row gives 35% zoom and half of the window empty | Smaller text than needed | Arrange groups by window shape | layout | `e03-layout-tools` |
| U22 | code | One notice slot; template deletion without question | Lost errors, accidental deletion | Stack and confirm | notices | `e02-feedback-surfaces` |

## Keyboard and accessibility

Good: every action is configurable, terminals keep the keys they need, contrast of main text is 12:1 or better. Missing: moving between terminals by direction, visible focus on all controls (code reading), Windows animation setting, screen reader. MUTED text is 4.2:1 on raised surfaces and 3.7:1 on hover, under the 4.5:1 target. Tasks: `e03-keyboard-navigation`, `e02-control-states`, `e02-accessibility`, `e02-design-tokens`.

## Speed-sensitive interactions

Camera flights, dragging many objects, panning over previews, opening the palette and Mission Control. Budgets are in `PERFORMANCE_PLAN.md`.
