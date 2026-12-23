# Product specification, Orbit 2.0 Spatial Workspace

What each part must do. The tasks hold the detail and the acceptance tests; this page holds the rules shared by an epic. Order of priority when rules conflict: no data loss, no wrong terminal input, honest state, low resource use, then features.

Out of scope: other AI providers, voice, cloud, accounts, remote servers, autonomous agents, automatic answers to permissions, features that need a paid API. PowerShell, cmd and custom programs stay first-class.

## E01 Foundation
Version 1 data opens without loss. One saved-format version for 2.0. Three gates close the milestones (`EXECUTION_WAVES.md`).

## E02 Interface
Follow `DESIGN_SYSTEM.md`. No control for a missing feature. Every bar can be hidden except the attention sign. Usable from 960x600 logical pixels.

## E03 Canvas
All objects share selection, movement, snapping and undo. User input always interrupts an animation. Nothing rearranges itself without a request. The temporary preview never changes camera, selection, keyboard owner or read state, and sends nothing to a program.

## E04 Terminals
Three levels of detail: at rest (kind, name, state, one action), hover or selection (project, branch, activity, duration, actions), inspector (the rest). Unknown values are called unknown. Ending a process always asks, except for one that has already ended.

## E05 Semantic zoom
Overview: identity, project, state, duration, activity from events. Preview: useful rows, one action. Interactive: the real terminal. The level comes from readable size, with a margin against flicker. Hidden terminals keep running and are not drawn.

## E06 Attention
Silence is not a problem. A finished response is not a finished task. Acknowledging or snoozing changes only the alert. Reported and inferred are always distinguished. Orbit never answers, approves or submits. The intervention mode moves on only after a resolution reported by an event or a user's action, and never while the user types.

## E07 Composer and templates
A launch starts programs and sends nothing: no prompt, no hidden instruction. The command line can be read before launch. Templates never contain conversation identifiers or environment values, and imported commands are shown before use.

## E08 Whiteboard
Objects live beside terminals in the same workspace. Text is saved in clear on this computer, at most 64 KB per object. Images are files named by hash, not data in the JSON. Unknown kinds are preserved.

## E09 Prompts
Plain replacement of six variables, no scripts, no environment, no AI. The user sees and can edit the exact text, inserts it, then presses Enter in the terminal.

## E10 Git
Reading only, through the trust check, except creating a worktree when the user asks. Never reset, delete, stash, commit, push, merge or check out. Conflict levels: same repository, same working tree, possible overlap, confirmed overlap, unknown.

## E11 Usage and resources
Separate words for: input, output, cache read, cache creation, context occupancy, theoretical API equivalent, reported subscription limit, billed cost (never known by Orbit). Missing data is Not available, never zero. Reading transcripts requires consent and keeps numbers only. Orbit, sessions and other programs are shown apart.

## E12 Continuity
Four different words: restore the layout, reopen a shell, resume a conversation, and live process (never recovered after Orbit closes). The history holds event names and times only, can be cleared and turned off.

## E13 Links and handoff
A link describes; it never acts. Only the user confirms a dependency. A handoff is a document filled with known facts and blanks, inserted by the user.

## E14 Files and boards
Reading and organising, not an editor. One folder level at a time, ignored files respected. Boards never move a card alone.

## E15 Web preview
Optional and measured first. The normal build keeps its promise of no browser engine. Local addresses only, no bridge between page and program. Opening the browser stays the fallback.

## E16 Crew Mates
Reading only. Orbit never writes under `crew/`, nor starts, claims or closes a task. Invisible for projects without it.

## E17 Performance
Budgets in `PERFORMANCE_PLAN.md`. An unused feature costs nothing at idle. No optimisation without a measurement.

## E18 Open source
First Claude session in three clicks for a new user; plain terminals complete without Claude Code. No publication without the owner.

## Keyboard

Rules: plain keys, Ctrl+letter and Alt+letter belong to the terminal. While a terminal is active, Orbit may take Ctrl+Shift and Ctrl+0. Ctrl+Alt with a character is AltGr on AZERTY and other layouts, so it is never a default. Single keys work only on the canvas.

Taken in 0.1 with Ctrl+Shift: A B C D F G H J K M N U V W, comma, Enter, Up, Down.

Candidates for 2.0, to be checked by `e01-shortcut-contexts` against PowerShell, cmd and Claude Code:

| Action | Candidate |
|---|---|
| Mission Control | Ctrl+Shift+E |
| Handle interventions | Ctrl+Shift+I |
| Next view (forward) | Ctrl+Shift+Y |
| Fit selection | Ctrl+Shift+L |
| Inspector | Ctrl+Shift+O |
| Prompt library | Ctrl+Shift+P |
| Timeline | Ctrl+Shift+T |
| Distraction-free | Ctrl+Shift+X |
| Neighbour left, right | Ctrl+Shift+Left, Right |
| Neighbour above, below | Ctrl+Shift+PageUp, PageDown |
| Temporary preview | hold Ctrl+Shift, pointer over a session |
| Canvas only | V select, H pan, T terminal, C Claude, N note, F2 rename, arrows |

Risk to check by hand: Windows can use Ctrl+Shift to change keyboard layout.
