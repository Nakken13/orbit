# Architecture

| Part | Role |
|---|---|
| `src/pty.rs` | ConPTY, process, job object. Three small threads per terminal: read, write, wait |
| `src/terminal/` | Emulation (`alacritty_terminal`), input encoding, palette, glyph meshes and their cache |
| `src/claude/` | CLI discovery, session hook settings, pipe server, agent state machine |
| `src/bin/orbit-hook.rs` | Hook bridge started by Claude Code |
| `src/model.rs` | Workspaces, sessions, groups, pile order, undo history |
| `src/model/template.rs` | Templates: what is kept of a workspace, opening in another base folder, the example. `file`: export and the checks of an import |
| `src/objects/` | Canvas objects beside terminals: saved data, one file per kind of content; copies as text (`clip`) |
| `src/persist.rs` | Versioned JSON, atomic replacement, upgrades, backups |
| `src/timeline.rs` | History of session events on disk: limits, clearing, pages |
| `src/prompts.rs` | Prompts: saved data, filling of the variables, Markdown import and export |
| `src/usage/` | Token counts from Claude Code transcripts: one line (`transcript`), all files (`index`), thread (`mod`) |
| `src/git.rs`, `src/git/` | Repository metadata and worktrees. `trust`: rules judged from files. `checked`: the check before every question to Git. `checkout`: which of the user's filters run while a worktree is filled. `run`: Git with a limit on time and output. `untracked`: files Git does not know. `query`: changes, diff, log, branches. `watch`: one thread that keeps the answers on screen up to date. `conflicts`: which sessions share a tree, and whether both edit. The same file is never claimed: file names do not cross the hook pipe |
| `src/launch.rs` | Launch queue: whose turn it is, limits, checks before a start. Knows neither window nor processes |
| `src/markdown.rs` | Markdown as blocks of styled words, for documents; HTML stays text, nothing is fetched |
| `src/letters.rs` | Letters that a reader cannot see, for pasted, inserted and imported texts |
| `src/files.rs` | Folders of a project, one level at a time, ignore files respected; one thread reads the open ones and follows changes under the root |
| `src/recovery.rs` | What to reopen: last state and use of each session, the last choice, grouping by folder |
| `src/geometry/` | World rectangles and camera (`mod`), level of `detail`, arrangements (`arrange`), snapping and equal gaps (`snap`), the next frame in a direction or in reading order (`neighbour`) |
| `src/settings.rs` | Preferences |
| `src/settings/shortcuts.rs` | Actions with their context and default shortcut, reserved defaults, conflicts |
| `src/app/mod.rs` | Window state, lifecycle and the frame loop |
| `src/app/{sessions,camera,edit,clipboard,restore}.rs` | Starting and ending sessions; camera movement; layout edits, with arrangements in `edit/arrange`; copy and paste; damaged files and reopening |
| `src/app/insert.rs` | The one way for a feature to put text into a terminal: preview, checks, paste without Enter |
| `src/app/{keyboard,status,widgets}.rs` | Keyboard owner; session states shown to the user; painting helpers |
| `src/app/inspector.rs` | Panel about the selected session. `SLOTS` takes the sections of other features |
| `src/app/files/` | Panel with the file tree of a session's folder (`mod`), a file name as text for a terminal (`typed`) |
| `src/app/composer/` | Starting several sessions: follows the queue (`mod`), its line and list (`panel`). Preparing them: entries and their problems (`entry`), places (`place`), folders, programs and memory looked up on threads (`facts`), the draft (`draft`), the dialog (`dialog`, `board`, `form`), what stays for the inspector (`texts`). Templates (`templates/`): the list (`browse`), the chosen one (`details`), saving (`save`), a file before it is added (`review`) |
| `src/app/timeline.rs` | The history as a view: pages asked of the store, grouped rows, filters, clearing |
| `src/app/mission/` | Mission Control: keys and actions (`mod`), filters and a stable order (`list`), drawing (`panel`) |
| `src/app/controls/` | Buttons, fields, choices, menus, lists and parts of forms with all their states, and the ring of the keyboard |
| `src/app/objects/` | What a kind of object draws and edits (`Face`, `Editor`), one file per kind; what the toolbar and the menus offer to make (`OFFERS`); the edited object (`editing`) |
| `src/app/canvas/` | Order of drawing (`mod`), terminal frames (`card/`), pointer input and steps by keyboard (`input/`), frames of objects and what a gesture draws (`frames`), groups and what a drop would change (`groups`), the panel shown while Ctrl+Shift is held (`peek`), the result of an arrangement before it is applied (`arranging`) |
| `src/app/chrome/` | Floating bars, one file each: `identity`, `attention`, `toolbar`, `minimap`, `monitor`, `marks`, `menus`, `notices`, `empty` |
| `src/app/dialogs/` | Shared parts (`mod`) and one file per dialog |

## Flow

Output: reader thread, emulator, `Waker`. The wake delay depends on visibility: 4 ms active, 33 ms
interactive, 250 ms preview, none in overview, off-screen or minimized. An idle window draws
only the load line and the open inspector, every 2 s, and the durations in view when their text changes:
every second for a minute, then every minute. It also draws the end of a snooze. Without them it draws
nothing.

Load and resources (`src/app/resources.rs`) are sampled on threads: the computer in `src/platform/load.rs`,
Orbit and each session through its job object in `src/platform/process.rs`. Every 2 s while a figure is on
screen, every 10 s when only the memory warning needs it or the window is minimized, never when both the bar and
the warning are off.

The level of a card (interactive, preview, overview) comes from the height of its text cells in physical
pixels and from its size on screen (`src/geometry/detail.rs`), with a margin to leave a level. It is held
while the camera or a gesture moves, then changes once.

A preview is an excerpt of the grid: the last rows that say something, at least 11 points high. One cache
holds the geometry of all excerpts (`src/app/canvas/card/preview.rs`), at most 16 MB. The one drawn the
longest ago leaves first, and those on screen share the room, so none is made again at each frame. An
excerpt is made again after output, at most four times per second, and never for a hidden terminal. While
the camera moves it keeps its size, then is made once for the new one.

Input: `raw_input_hook` sends keys either to the UI or to the single active terminal, never both. What has
the keyboard (`Owner`) decides which shortcuts may act; the rule is in `docs/orbit-2/PRODUCT_SPEC.md` § Keyboard.

`App::go` (`src/app/canvas/input/navigate.rs`) moves the keyboard to a neighbour only if its terminal runs and can
be read in the view that the camera goes to. Otherwise it only selects, and the canvas has the keyboard.

A feature adds an action with one line in `actions!` (`src/settings/shortcuts.rs`) and one arm in `App::run`. It adds
preferences with a struct in its own module, one line in `settings::Blocks`, and one line in `BLOCKS`
(`src/app/dialogs/settings.rs`) for the function that shows them; `src/app/chrome/monitor.rs` is an example.

Launch: everything that starts several sessions calls `App::start_several`. A session gives its place to the next one
when Claude reports that it is ready, when a shell has its process, or when the patience of `Limits` is over.
A Claude session that reports no state keeps its place until then. While the window is minimized eframe calls only
`App::logic`, which goes on with the launch.
Cancelling only concerns sessions without a process. On exit Orbit waits for programs that are being created.

Attention: hook, `orbit-hook`, named pipe, `Tracker` (state machine), then the queue, borders, minimap
and optional toasts. This runs on pipe threads, so it works while minimized. Terminal text is never
inspected to guess a state. `src/claude/EVENTS.md` gives the decision for each Claude Code event. When settings
turn hooks off, `policy.rs` finds out and the session is Unknown with the reason. What happened, as opposed to
the current state, goes to `Hub::feed`, a bounded list that any number of readers follow at their own pace.

Mission Control is a dialog, so no terminal has the keyboard while it is open. It reads the states and writes only
acknowledgements and snoozes. The order of its rows is made when it opens, for a new filter and on request.

Closing: the console is closed, the program gets a grace period, then only its own process is ended.
Quitting waits for terminals that are still closing.
`App::start` never starts a session whose last program is still ending or being created: it waits, so restarting
and reopening cannot give one conversation to two processes. What the user launched from it, such as an editor,
goes on.
The last 20 closed sessions stay in memory, never on disk, and are reopened through the launch queue.

The inspector takes a strip at the right: `App::view` is what remains, so fit, focus and the marks of sessions
out of view keep clear of it. It follows `Hub::feed` and measures the processes of one session every 2 s on a
thread, both only while it is drawn. A press in it takes the keyboard from the terminal; closing it gives it
back (`PanelKeys` in `src/app/keyboard.rs`).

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

A frame only copies the document; the thread that writes also turns it into JSON, which takes tens of
milliseconds for many long texts.

A template keeps its folders as they were; opening replaces the folder that all of them have in common by the
chosen one. In a file they are relative to it, and left out when they have nothing in common. The file has
types of its own (`model/template/file.rs`), so a new field of a session is not exported by accident. An
import refuses folders that lead elsewhere, characters that cannot be seen in a command, and options that
Orbit does not run, and leaves out objects of unknown kinds. The folders of an imported template stay relative
in the saved workspace file; an Orbit from before this cannot open such a template in the right place.

Version 2 adds `objects` to workspaces and templates. An object whose kind, or form of a known kind, this
build cannot read keeps its content as the exact JSON text (`Content::Unknown`): it can be moved, grouped,
deleted and undone, and is saved unchanged. This covers `content` only: a field that a later build adds to
the object itself, or to a kind that still reads, is dropped when an earlier one saves. The same goes for the
shortcut of an action that this build does not have. A text holds at most
64 KB; a longer one in the file is kept as unknown content. Plain text and sticky notes are one kind, `text`:
a note is a text with an accent. While the zoom changes, their letters are scaled; they are
laid out again 90 ms after it stops, or earlier when scaling would leave the sizes that letters may have.
Each frame lays out a few texts at most; a note whose text has to wait shows its first line
(`src/app/objects/zoomed.rs`).

A checklist (`checklist`) is saved as a title and items, and held as one text, a line for the title and for
each item, with a state for each item. It is laid out and edited like the text of a note. An edit keeps the
states with their lines: it replaces one part of the text and leaves the caret behind it. The undo of egui does
not know states, so the edit has its own. A checklist is never longer than the note it can become may be.
Nothing but the user changes a state.

Objects and sessions share one pile through `order`. A session without `order` was just added and lies on
top. The undo history holds, for objects, only what each edit changed, including the whole object when it was
created or deleted; undo never brings a closed terminal back.

The selection holds sessions and objects alike, and every layout edit applies to both. A new kind of object
adds a variant to `Content` and implements `Face`; selection, moves, sizes, copies and undo come with it.
`App::editing` is the one object edited in place. It is never set beside an active terminal: starting an edit
clears `active`, and `give_keyboard` ends the edit. The edit is over when its control loses the keyboard,
whatever took it, and is then recorded as one step.

Copied objects are JSON text that begins with `{"orbit_objects":`. Any program can write such a text, so
`clip::decode` limits its size and count, refuses invalid frames and gives every object a new identity.
Terminals are never copied: their folders and commands would be readable by every program. A text with
another beginning becomes a note.

A composed word belongs to whoever had the keyboard when it began (`App::word` in `src/app/keyboard.rs`),
because Windows delivers it after a click elsewhere, with an empty preedit just before it.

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

The window starts it after the hub, unless its files are read only, and drops it after the sessions ended.
`app/timeline.rs` asks for pages of 500 events, groups the tools of one session into one row and draws only the
rows in view. When the user was away is kept in memory only.

### Reopening

`recovery.rs` keeps in `reopen.json` the last state of each session, when it was last used, and which ones the user
chose to reopen. It is a `Saved` document apart from the workspaces because it changes with every change of state.
Losing it loses no work, so a damaged one is replaced without a question. It is written at a change of
state and before the programs end on exit; the time of a session that is only being used waits for one of those.
While the workspaces cannot be saved it is not written either, because their sessions would look deleted.

`src/app/restore.rs` offers the sessions that were loaded and have not run since. They start through the launch
queue. No process of an earlier run is ever found again.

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

### Usage

`usage/` counts the tokens of Claude Code sessions from the transcripts that Claude Code writes. It is off until
the user turns it on. While it is off no transcript is opened, and turning it off deletes `usage.json`. The
sources that were compared, and what the figures cannot tell, are in `docs/orbit-2/ARCHITECTURE_PLAN.md`,
section Token sources.

- **Which sessions**: those that Orbit shows. A session that is not shown any more is forgotten. If the user asks
  for all sessions, also every other one in the default folder of Claude Code, and in the folders of the sessions
  shown.
- **What is kept**, in `usage.json`: sums by day, model and chain for each session, the name of its project folder,
  the size of its context, and how far each file was read. Identifiers of answers and paths of files are kept as
  hashes. No text of a message is kept: `transcript.rs` gives out figures and names only, and a model name that
  does not look like one becomes "unknown model".
- **The file is only a cache.** The index equals a new count of those sessions: which file counts an answer that is
  in several does not depend on the order of reading. A test makes 400 random changes and compares every figure.
  So there is no backup and no upgrade step: a damaged file or another version causes a new count. When a
  transcript is deleted, its figures go too, at the next `scan`.
- **Reading**: a file with the same size and time is not opened. Otherwise only the lines after the last whole one
  are read. A shorter file, or one with other bytes just before that place, is counted again. So are the sessions
  that share answers with it.
- **Work**: one thread of the lowest priority reads one file at a time and takes orders in between. `look` reads
  one session where something happened, after 2 s, so that events that come together cause one reading. Figures
  are shown once all the files that wait are read, never a part of them. It saves once a minute at most, and at the
  end. Nothing runs while nothing happens.
- **Not available** instead of zero, for a session: no transcript, no answer yet, a file that cannot be read, or
  newest answers in a form that Orbit does not know. Totals say how many sessions and lines are missing from them,
  and whether everything was read. A percentage of the context needs the window size given by Claude Code.

The window does not start it yet: that comes with the panel that explains the figures and asks for consent.

## Trust boundaries

- Terminal output is untrusted: titles are display text, links need Ctrl+click, and clipboard writes
  count only from the active terminal in a focused window. Clipboard reads are refused.
- Repositories are untrusted: Git runs on its own only when every configuration key is on a harmless
  list and Git agrees on which repository it is. Otherwise worktree creation asks for trust.
- Reading a repository changes no byte of it, index included, and starts none of the user's own filters,
  diff tools or signature checks: `.gitattributes` could choose the files they run on. A file kept by
  such a filter (Git LFS) can therefore show as changed when only its date is.
- Git is never asked about untracked files: it would open what a `.git` in any folder points to, such as
  a network share. Orbit walks the folders itself and enters no link; Git only tells which names are
  ignored. A repository is refused when its index has unusual names or modes, when a link stands in
  place of a tracked folder or inside `.git` (`hooks` and `lfs` may be links), or when a tracked name is
  now a folder whose own `.git` leads to another computer or has settings that are not known as harmless.
  Links in the folders of single objects (`.git/objects/ab`) are looked for once per question; all the
  others before each start of Git. A name that ends with a space or a dot can mean two things in Windows:
  it is refused in paths and left out of lists.
- When Git creates a worktree, it opens the folder of every one it knows, and the shared directory that each
  record names (`gitdir` and `commondir` in `.git/worktrees/*`). A record that leads to another computer,
  through a link, or to another shared directory is left out of the list and prevents a new worktree, even
  in a repository the user trusts. The message names the record. One on the share that holds the repository
  itself is accepted, and so is a path of WSL or of a container, which leads to a folder of this drive, and one
  through a link to a folder on the way to the repository, such as the junction left where a folder was moved
  from. The repository of a folder is searched from where that folder really is, `..` and links resolved.
  A relative `gitdir` must be near from the record and from the repository folder: Git before 2.48 reads it
  from where it runs.
- Nothing may already be at the place of a new worktree. A link there is not followed.
- The checkout of a new worktree runs the user's filters, so that Git LFS files arrive whole. No filter
  runs, and LFS files stay pointers until `git lfs pull`, when the repository could send Git LFS elsewhere:
  `HEAD` has a `.lfsconfig`; `.git/lfs` is a link or holds one; a remote is a share or any path, which a
  link could lead to one; a remote has no URL, since Git LFS then takes its name for one; remotes are kept
  in `.git/remotes` or `.git/branches`; or the repository's own settings rewrite addresses (`url.*`), set
  `lfs.storage` or `remote.lfsdefault`, or hold a line break or a name with `=`. A remote over
  HTTP, SSH or Git's protocol is contacted, even one planted in a copied folder: accepted, so that
  ordinary clones keep their files.
- Pastes with several lines are shown in full first, unless the program supports bracketed paste.
- Text of a feature goes through `App::insert`: the user sees its target and can edit it, and it is never sent.
  Control characters, letters that show nothing, marks that change the direction of text and line breaks at the end
  are removed. Several lines or a tab need bracketed paste. A text over 256 KB can only be copied. Nothing is written while Claude asks for a permission or an answer, when nothing
  runs, or when the program or its conversation changed since the preview. When Orbit does not know the state, the
  preview says so and the user decides.
