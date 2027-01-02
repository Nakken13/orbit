<p align="center">
  <img src="assets/orbit-sessions.gif" alt="Fifteen sessions on the canvas say that nothing needs your attention, then turn into the ring of the Orbit logo" width="800">
</p>

# Orbit

[![Version](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FNakken13%2Forbit%2Fmain%2FCargo.toml&query=%24.package.version&label=version&color=blue)](./CHANGELOG.md)
[![Checks](https://github.com/Nakken13/orbit/actions/workflows/checks.yml/badge.svg?branch=main)](https://github.com/Nakken13/orbit/actions/workflows/checks.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-yellow.svg)](./LICENSE)
[![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%201809%2B-0078D4)](#build-and-run)
[![Rust 1.95+](https://img.shields.io/badge/rust-1.95%2B-orange?logo=rust&logoColor=white)](#build-and-run)

A native Windows workspace for running many terminals, in particular Claude Code sessions, on one
zoomable canvas. Orbit shows which session needs you and why.

Written in Rust. No browser engine, network listener, telemetry or paid service.

![Orbit with several terminals on its canvas](assets/screenshot.png)

## Build and run

Requires Windows 10 1809 or later, Rust 1.95+ (MSVC) and the Windows SDK.

```
git clone https://github.com/Nakken13/orbit.git
cd orbit
cargo build --release
target\release\orbit.exe
```

`package.ps1` creates `dist\` with `orbit.exe` and `orbit-hook.exe`. Keep the two files together:
without `orbit-hook.exe`, Claude sessions run but report no state.

## Use

- **First start**: an empty workspace tells which Claude Code was found, and offers a Claude session, a plain
  terminal or several sessions. Settings, Shortcuts shows the first gestures again.
- **New terminal**: `+ New`. Choose Claude Code, PowerShell, Command Prompt or a custom program.
  The star next to the folder keeps it as a favorite, one click away next time. Right-click a favorite
  to remove it. Orbit suggests the folder of the terminal in use, else a recent folder or a favorite. A
  Claude session needs a folder; other terminals start in your user folder without one.
- **Move around**: wheel or middle-drag pans, `Ctrl`+wheel zooms at the cursor. Over the active
  terminal, the wheel scrolls its history.
- **Without a mouse**: `Ctrl+Shift` with Home, End, Page Up or Page Down goes to the terminal or note on
  the left, on the right, above or below, also from a terminal in use. Your typing goes with you when the terminal
  can be read. On the canvas, arrows select, `Shift` adds and Enter types in a terminal or edits a note.
- **Look elsewhere**: hold `Ctrl+Shift` with the pointer on a terminal, on its block in the minimap, on its row
  in the queue or on a mark at the window edge. A panel shows it, and the wheel scrolls the panel. Your view and
  your typing stay where they are. Settings can change the key or turn this off.
- **Arrange**: drag a header to move, or hold `Ctrl` and drag anywhere on a terminal. Drag an
  edge to resize. Select several terminals to group, align or arrange them. The menus of the canvas, of a
  selection and of a group arrange by window shape, project or state. Those of a selection and of a group also
  give equal gaps or one size. The result is shown while the pointer is on an entry; a click applies it, and
  undo takes it back in one step.
  Zooming never resizes a program; only resizing its frame does, by hand or with Same size.
- **Groups**: drop a terminal or a note in a group to add it, drag it out to take it away; a sign says which
  before you let go. Drag an edge of a group to resize it, as far as what it holds; what the frame only passes
  over does not join. A double click on an empty place also makes an empty group, to keep room for something.
  Its menu turns the background off or collapses the group: its terminals go on, and the box shows their
  number and the most urgent state. The command palette goes to any group.
- **Notes**: press `N`, double-click an empty place, or paste a text on the canvas. Double-click a note to
  write in it, Escape leaves. Its menu has six colors and three text sizes; a text without color lies on
  the canvas itself. Notes are selected, moved, copied and deleted like terminals. Copies leave terminals
  out; undo never brings one back. Notes are saved in clear text on this computer, at most 64 KB each.
- **Documents**: double-click an empty place and choose Document to write Markdown, or Markdown file… to
  show a file, which is read and never written. Headings, lists, task lists, emphasis, code, quotes, tables
  and links are shown; anything else, HTML included, stays text, and no picture is fetched. Ctrl+click opens
  a web link. The wheel scrolls the selected document. A file holds at most 2 MB, and network
  addresses are refused; Reload the file, in its menu, reads it again. Templates keep written documents, not files.
- **Snippets, links and references**: double-click an empty place and choose Code snippet, Web link, File
  reference… or Folder reference…. A snippet keeps code in fixed letters with a language label and a copy
  button. A link is a title, then an address on the next line; only `http` and `https` open, and `localhost`
  may be written alone. A reference opens a document, and only shows anything else, such as a program or a
  script, in its folder. A file that is gone says so and can be given another place. Paths are saved in clear
  text; a template file leaves them out.
- **Checklists**: double-click an empty place and choose Checklist. The first line is the title; Enter adds an
  item, Backspace removes an empty one, and pasted lines become items, with their state when they are written
  `- [x]`. Click a box to check it, also without editing; while editing, `Ctrl+Enter` checks and `Alt+Up` or
  `Alt+Down` moves the item, or drag its box. Title and progress stay in view when you zoom out. The menu turns a
  note with `- [ ]` lines into a checklist and back. Only you check items: a response of Claude never does.
- **Rename**: double-click the name in a header. Enter accepts, Escape cancels.
- **Attention**: the top bar counts sessions by state. Click a count to highlight its sessions and dim the
  others; Escape or a second click ends that. Right-click it to visit them in turn. `Ctrl+Shift+J` goes to
  the most urgent one.
  Acknowledging silences an alert; it does not answer it.
- **Mission Control**: `Ctrl+Shift+E` lists every session of every workspace, the most urgent first. Filter it or
  type a name, then go to a session, peek at its screen, acknowledge or snooze. Rows do not move while you use the
  list: what is new is announced above it.
- **History**: `Ctrl+Shift+T`, the top bar, the command palette or the menu of a terminal shows what happened: every session,
  one project or one session. Filter by type, search by session name, click an event to go to its session. After
  ten minutes away it marks where you left and counts what came since. It keeps event names and times only, and
  is kept for 30 days, cleared or turned off in the same place.
- **Inspector**: `Ctrl+Shift+O`, the header or the menu of a terminal shows its state and who reported it, last
  events, folder, branch, conversation, model and processes. Click a value to copy it.
- **Corner panel**: minimap, zoom, and load, at the bottom right: by default CPU and memory of the computer and
  the private memory of all sessions. Choose the figures or hide them in Settings. In a small window, or over the
  terminal in use, it becomes one row, and Map opens the minimap above it.
- **Resources**: a click on the load shows the computer, Orbit, the sessions and the other programs apart, and
  each session with its processes, to go to it or close it. A notice names the heaviest sessions when the
  computer's memory passes a level, 90% by default. Orbit ends nothing by itself.
- **Closing** a running terminal asks first and says what is lost, then lets the program exit before ending
  it. Reopen brings the terminal back until you quit Orbit, with a new process.
- **Restarting**, from the menu of a terminal, waits for the old process to end. Claude resumes its
  conversation, everything else runs its command again.
- **Reopening** Orbit restores the layout. Nothing starts by itself, unless you enable starting every terminal
  in Settings. A bar under the workspace name offers the terminals that are not running, by project, with their
  last state and last use. Your choice is offered again the next time. The programs are always new ones: a Claude
  session resumes its conversation when Orbit knows it, a shell opens with an empty history and runs its
  startup command.
- **Preparing several**: `Ctrl+Shift+S` lists terminals to launch together, each with its folder, model,
  arguments, place and exact command. Orbit sends nothing: instructions and prompts stay beside the session,
  in the inspector, and in clear in the saved workspace.
- **Templates**: Templates in the workspace menu lists them with what they hold and the commands they run. A
  template opens as a new workspace in the folder you choose, and nothing starts until you press Start all.
  Save as template lets you leave out notes, folders, models or instructions. A template can be exported to a
  file, without conversations, environment values or the path of its folder. A file from somebody else is
  shown with every command before it is added; Orbit cannot tell whether a command is safe.
- **Starting several**: a group, a template or a whole workspace starts two terminals at a time. A line
  under the workspace name counts them, names what failed and cancels what still waits.

### Shortcuts (all configurable in Settings)

| Action | Default |
|---|---|
| New terminal | Ctrl+Shift+N |
| Prepare several terminals | Ctrl+Shift+S |
| New shell / Claude session / note | T / C / N, on the canvas only |
| Select / pan | V / H, on the canvas only. Escape leaves pan |
| Command palette | Ctrl+Shift+K |
| Next session needing attention / queue | Ctrl+Shift+J / Ctrl+Shift+U |
| Mission Control | Ctrl+Shift+E |
| History | Ctrl+Shift+T |
| Handle interventions | Ctrl+Shift+I |
| Search sessions / find in terminal | Ctrl+Shift+F / Ctrl+Shift+H |
| Previous view / next view | Ctrl+Shift+B / Ctrl+Shift+Y |
| Fit all / fit selection | Ctrl+0 / Ctrl+Shift+L |
| Focus terminal | Ctrl+Shift+Enter |
| Go to the neighbour left / right / above / below | Ctrl+Shift+Home / End / Page Up / Page Down |
| Go to the next / previous in reading order | Ctrl+Shift+Space / Backspace |
| Select the nearest one / add it | Arrows / Shift+arrows, on the canvas only |
| Type in the selected terminal or edit the selected note | Enter, on the canvas only |
| Zoom in / out | Ctrl+Shift+Up / Ctrl+Shift+Down |
| Group / arrange / duplicate | Ctrl+Shift+G / A / D |
| Rename the selected terminal or group | F2, on the canvas only |
| Close terminal | Ctrl+Shift+W |
| Copy / paste | Ctrl+Shift+C / Ctrl+Shift+V |
| Inspector | Ctrl+Shift+O |
| Minimap / settings | Ctrl+Shift+M / Ctrl+Shift+, |
| Distraction-free mode: hide the bars and dim the rest | Ctrl+Shift+X |
| Undo / redo layout | Ctrl+Z / Ctrl+Y (go to the program while a terminal is active) |

`Ctrl+C` copies when text is selected and interrupts otherwise.

## Claude Code integration

Orbit starts `claude` with `--settings <file in Orbit's data folder>`. That file adds lifecycle hooks
for this session only. They merge with your own hooks; your Claude settings files are not touched.

Each hook runs `orbit-hook.exe`, which tells Orbit what happened: the event, identifiers, and the names
of the tool, the model and its effort level ([full list](SECURITY.md#boundaries)). This goes over
a named pipe restricted to your Windows account, with a per-terminal token. Prompts, tool input, output
and paths stay in the hook process. The bridge never answers a permission, prints nothing, and gives up
after 0.7 s if Orbit is unavailable. States it deduces rather than receives are marked "inferred".

Versions older than 2.1.200 run as plain terminals, without states.

## Data

`%APPDATA%\Orbit` (or `ORBIT_DATA_DIR`) holds workspaces, settings, and the last state and last use of each
terminal. Terminal content, typed input and environment overrides are not saved. The commands and arguments
you configure for a terminal are.

## Tests

```
cargo test
cargo run --release --example gallery -- four 1920 1080 1 out.png
cargo run --release --example bench -- idle 10 8
```

Tests, benchmarks and screenshots use `orbit-fixture`, never the real Claude Code.
See ARCHITECTURE.md, DECISIONS.md, PERFORMANCE.md, PROGRESS.md and TASKS.md.

## License

[MIT](LICENSE)
