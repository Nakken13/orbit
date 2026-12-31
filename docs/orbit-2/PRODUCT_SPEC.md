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
Three levels of detail: at rest (kind, name, state, duration, project and branch when there is room, see `DESIGN_SYSTEM.md` § Density), hover or selection (activity, actions), inspector (the rest). Unknown values are called unknown. Ending a process always asks, except for one that has already ended.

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

Each action has a context in `src/settings/shortcuts.rs`:

| Context | Acts |
|---|---|
| Everywhere | always on the canvas; while a terminal or a text field has the keyboard, only with Ctrl+Shift, Ctrl+Alt or Ctrl+0. A text field keeps Ctrl+Shift with Home, End, arrows, Backspace and Delete, which select and delete in it: the text typed next must not go to a terminal. Only zooming may use them there |
| Canvas | with any key, only when no terminal is active, no text field is focused and no menu is open. An active terminal in which nobody can type (too small, off-screen, never started) does not count. One that has ended or could not start does, and so does one that the camera is moving to, because the user may be typing |

Every action acts on the canvas, so two actions never share a combination, whatever their contexts. A combination chosen by the user wins over a default: the action whose default it was has no shortcut, and Settings names the action that has it.

Going to a neighbour or to the next one in reading order gives a terminal the keyboard, if it runs and can be read in the view that the camera goes to. Otherwise it is only selected and the canvas has the keyboard. Arrows only select. The camera makes the smallest move that shows the target, and zooms out only for one that is larger than the view. With nothing selected, the first step takes what is nearest to the middle of the view. Collapsed groups are left out. A step closes an open menu. In a few layouts of very different sizes a direction does not lead to every object; reading order always does.

Taken in 0.1 with Ctrl+Shift: A B C D F G H J K M N U V W, comma, Enter, Up, Down.

### Keys used by programs

Checked on 2026-12-23. A test in `src/settings/shortcuts.rs` holds the full lists and fails when a default takes one of these keys from an active terminal.

| Program | Source | With Ctrl+Shift | Others |
|---|---|---|---|
| PowerShell | PSReadLine 2.0.0 on this computer and its current `KeyBindings.cs`, Windows mode | C copy, Enter insert a line below, Left and Right select a word, 2 completion menu | Ctrl with A C H L R S V W X Y Z, ], Space, Enter, Backspace, Delete, Left, Right, Home, End, PageUp, PageDown; Alt with a digit, A D H, period, minus, question mark, F7; Ctrl+Alt+question mark; F1 to F4, F8 |
| cmd | doskey page | none | F1 to F9, Alt+F7, Alt+F10, Ctrl+Left, Ctrl+Right, Ctrl+Home, Ctrl+End, Ctrl with C D F S Z |
| Claude Code | key binding and interactive mode pages | C copy (full screen), minus undo | nearly every Ctrl+letter, Ctrl+X chords; Alt with B D F M O P T V W Y; Shift with arrows, Home, End, Tab |

Two defaults of 0.1 are on these lists and stay: Ctrl+Shift+C copies on both sides; Ctrl+Shift+Enter hides "insert a line below" of PowerShell, where Ctrl+Enter inserts one above.

### Defaults for 2.0

Reserved in `src/settings/shortcuts.rs`. A feature moves its line to the list of actions when it exists.

| Action | Default |
|---|---|
| Mission Control | Ctrl+Shift+E |
| Handle interventions | Ctrl+Shift+I |
| Next view (forward) | Ctrl+Shift+Y |
| Fit selection | Ctrl+Shift+L |
| Inspector | Ctrl+Shift+O |
| Prompt library | Ctrl+Shift+P |
| Timeline | Ctrl+Shift+T |
| Distraction-free | Ctrl+Shift+X |
| Neighbour left, right | Ctrl+Shift+Home, End. Not Left and Right, which select words in PowerShell |
| Neighbour above, below | Ctrl+Shift+PageUp, PageDown |
| Next, previous in reading order | Ctrl+Shift+Space, Backspace. A group is read to its end first |
| Temporary preview | hold Ctrl+Shift for 150 ms, pointer over a session. Right Ctrl or off in Settings |
| Canvas only | V select, H pan (Escape leaves it), T terminal, C Claude, N note; arrows select, Shift+arrows add, Enter types or edits, F2 renames |

The preview ends with the first frame after the keys are released, the window loses the focus, or another key or a button is pressed; then the keys must be held again. AltGr is Ctrl and Alt, so with Shift it does not count. The terminal in use has no preview over its own card while it can be read there.

Windows can use Ctrl+Shift to change the keyboard layout (`HKCU\Keyboard Layout\Toggle`). It is off on the owner's computer (checked on 2026-12-31: all three values are 3). Where it is on, a hold without another key may also change the layout: Settings says so and offers Right Ctrl.
