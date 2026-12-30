# Architecture

| Part | Role |
|---|---|
| `src/pty.rs` | ConPTY, process, job object. Three small threads per terminal: read, write, wait |
| `src/terminal/` | Emulation (`alacritty_terminal`), input encoding, palette, glyph meshes and their cache |
| `src/claude/` | CLI discovery, session hook settings, pipe server, agent state machine |
| `src/bin/orbit-hook.rs` | Hook bridge started by Claude Code |
| `src/model.rs` | Workspaces, sessions, groups, templates, pile order, undo history |
| `src/objects/` | Canvas objects beside terminals: saved data, one file per kind of content |
| `src/persist.rs` | Versioned JSON, atomic replacement, upgrades, backups |
| `src/timeline.rs` | History of session events on disk: limits, clearing, pages |
| `src/prompts.rs` | Prompts: saved data, filling of the variables, Markdown import and export |
| `src/git.rs` | Repository metadata read from files; Git runs only for the opt-in dirty check and worktree creation |
| `src/geometry/` | World rectangles and camera (`mod`), level of `detail`, `arrange`, `snap` |
| `src/settings.rs` | Preferences |
| `src/settings/shortcuts.rs` | Actions with their context and default shortcut, reserved defaults, conflicts |
| `src/app/mod.rs` | Window state, lifecycle and the frame loop |
| `src/app/{sessions,camera,edit,clipboard,restore}.rs` | Starting and ending sessions; camera movement; layout edits; copy and paste; damaged files and reopening |
| `src/app/{keyboard,status,widgets}.rs` | Keyboard owner; session states shown to the user; painting helpers |
| `src/app/controls/` | Buttons, fields, choices, menus, lists and parts of forms with all their states, and the ring of the keyboard |
| `src/app/canvas/` | Order of drawing (`mod`), terminal frames (`card/`), pointer input (`input/`), group frames (`frames`) |
| `src/app/chrome/` | Floating bars, one file each: `identity`, `attention`, `toolbar`, `minimap`, `monitor`, `marks`, `menus`, `notices`, `empty` |
| `src/app/dialogs/` | Shared parts (`mod`) and one file per dialog |

## Flow

Output: reader thread, emulator, `Waker`. The wake delay depends on visibility: 4 ms active, 33 ms
interactive, 250 ms preview, none in overview, off-screen or minimized. An idle window draws
only the load bar, every 2 s; without that bar it draws nothing.

Input: `raw_input_hook` sends keys either to the UI or to the single active terminal, never both. What has
the keyboard (`Owner`) decides which shortcuts may act; the rule is in `docs/orbit-2/PRODUCT_SPEC.md` § Keyboard.

A feature adds an action with one line in `actions!` (`src/settings/shortcuts.rs`) and one arm in `App::run`. It adds
preferences with a struct in its own module, one line in `settings::Blocks`, and one line in `BLOCKS`
(`src/app/dialogs/settings.rs`) for the function that shows them; `src/app/chrome/monitor.rs` is an example.

Attention: hook, `orbit-hook`, named pipe, `Tracker` (state machine), then the queue, borders, minimap
and optional toasts. This runs on pipe threads, so it works while minimized. Terminal text is never
inspected to guess a state. `src/claude/EVENTS.md` gives the decision for each Claude Code event. When settings
turn hooks off, `policy.rs` finds out and the session is Unknown with the reason. What happened, as opposed to
the current state, goes to `Hub::feed`, a bounded list that any number of readers follow at their own pace.

Closing: the console is closed, the program gets a grace period, then only its own process is ended.
Quitting waits for terminals that are still closing.

## Saved data

`workspaces.json` and `settings.json` each implement `Saved`: a file name and an ordered list of upgrade
steps. The version is the number of steps plus one, so it cannot change without a step. Opening a file
upgrades it in memory. The first save of a session that changes a file first keeps what it replaces:

| Current file | Kept as |
|---|---|
| Older version | `*.v1.json`, never replaced; the save stops if this copy fails |
| Good | `*.bak1.json` to `*.bak3.json`, newest first, rotated at most once per session |
| Damaged | `*.corrupt-<time>.json`; the save stops if this copy fails |
| Unreadable, refused by an upgrade step, or from a newer Orbit | Not touched; nothing is saved over it |

Opening moves a file only in one case: damaged without any backup, it is renamed `*.corrupt-<time>.json`.
With a good backup it stays in place until the user chooses to restore or start empty; a declined backup is
copied to `*.kept-<time>.json`. With a backup that cannot be read at that moment, the file counts as
unreadable. While a file is not saved, a notice says so until dismissed.

Version 2 adds `objects` to workspaces and templates. An object whose kind, or form of a known kind, this
build cannot read keeps its content as the exact JSON text (`Content::Unknown`): it can be moved, grouped,
deleted and undone, and is saved unchanged. This covers `content` only: a field that a later build adds to
the object itself, or to a kind that still reads, is dropped when an earlier one saves. The same goes for the
shortcut of an action that this build does not have. A text holds at most
64 KB; a longer one in the file is kept as unknown content.

Objects and sessions share one pile through `order`. A session without `order` was just added and lies on
top. The undo history holds, for objects, only what each edit changed, including the whole object when it was
created or deleted; an ended terminal never comes back.

Rule for 2.0: one version bump, from 1 to 2, made by the object model. Every later 2.0 field is additive
with `#[serde(default)]` and changes neither the version nor an existing field. That does not cover a new
value of a saved enum (`Kind`, `Action`): an earlier 2.0 build would call the whole file damaged, so the
enum needs a tolerant reader before 2.0 is released. A released step is never edited. Any change to saved data runs `cargo test --test persistence`, which opens version 1 files.

### History

`timeline.rs` reads `Hub::feed` and writes `timeline/<year>-<month>.jsonl`, one event per line: time, type,
terminal, folder name, tool name, and whether it was inferred. The terminal and the tool must look like
identifiers, never like a sentence or a path, and the folder name comes from the launch folder, so no field can
hold a prompt. One thread does all the work on disk, in batches of 2 s; a second one sleeps in the
feed. Nothing runs while no event comes, and nothing is written while the history is off.

These files are not `Saved` documents: they have no version and no backup, so that clearing leaves no copy. A
line that cannot be read is skipped. A field or an event type may be added; an earlier build skips a type it
does not know. The order of the fields matters only for speed. The history is kept 30 days and 20 MB by default. The
limits are applied at start, then with the first event of each day and whenever the files are too large. They
trust the clock: one set far ahead makes everything too old.

The window does not start it yet: that comes with the view that can clear it and turn it off.

### Prompts

`prompts.rs` keeps the prompts in `prompts.json`, a `Saved` document with its own version. A prompt is for every
folder or for one project folder and what is below it.

`fill` replaces six names between double braces in one pass. A value is never read again, nothing is run and no
environment variable is read. A name without a value, or that Orbit does not know, stays in the text and is listed.
A text longer than 1 MB is refused.

A prompt is exported as one Markdown file: a header of `field: value` lines, with values written as JSON, then the
body as it is. It holds everything but the identifier, so also the project folder and the last use. A failed export
leaves no file. An import is three steps: `read_files` reads all the files or gives every problem, `Library::review`
finds the prompts with the same name for the same project, and `Library::import` applies what the user chose. By
default nothing stored changes, and a file is skipped only when a prompt of that name is stored or when an earlier
file has the same text. The path of an imported project is only compared, never opened, because it may lead to
another computer.

No window uses it yet: that comes with the prompt library.

## Trust boundaries

- Terminal output is untrusted: titles are display text, links need Ctrl+click, and clipboard writes
  count only from the active terminal in a focused window. Clipboard reads are refused.
- Repositories are untrusted: Git runs on its own only when every configuration key is on a harmless
  list and Git agrees on which repository it is. Otherwise worktree creation asks for trust.
- Pastes with several lines are shown in full first, unless the program supports bracketed paste.
