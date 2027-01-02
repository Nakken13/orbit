# Decisions

1. **egui/eframe with OpenGL (`glow`)**. An empty wgpu window used 170-190 MB private on every backend
   and GPU tried here; `glow` used 48-116 MB. The memory target matters more than wgpu.
2. **`alacritty_terminal` for emulation**. Mature VT handling; Orbit owns rendering and input.
3. **Hooks, not screen scraping**. States come only from Claude Code lifecycle events.
4. **Session-scoped `--settings`**. Merges with user hooks and never edits their files.
5. **Separate bridge executable**. Each hook costs a tiny process start, not a GUI binary.
6. **Camera and PTY size are independent**. Zoom scales meshes; only frame size changes the grid.
7. **Restored sessions wait for a click**. Reopening must not start ten agents.
8. **Git metadata read from files**. Avoids processes and repository-configured programs.
9. **SECONDARY and MUTED are lighter than in the brief**, for text contrast. MUTED still falls below 4.5:1 on the
   lighter surfaces, so it is used only on canvas, terminal and surface; tests check both.
10. **Permission is pink, and buttons that end something have a red of their own**. The two reds of
   Permission and Error had a contrast of 1.08. Error, Permission and Rate limited also have a shape
   in the minimap, drawn inside the block: a clip would cost one draw call each.
11. **`memchr` to search the history** (MIT or Unlicense). Finding the lines of a full history byte by byte
   took 36-41 ms; with `memchr`, 12 ms, on the same busy machine. Nothing is added to the build:
   `serde_json` and `vte` already use it. The standard library has no backward search in bytes.
12. **One module draws every control** (`src/app/controls/`). egui's own widgets stay underneath for input and
   accessibility. The keyboard ring has a color of its own, since the white of a selected control would hide it.
13. **Motion stops when Windows or the switch says so**. The switch reduces motion, as in version 1; it
   cannot bring back animations that Windows turned off.
14. **A terminal is interactive from 11 px cells, not from a zoom**. The same zoom is readable or not according
   to the font and the display scale. For the active terminal 8 px are enough when it is new, typed in or
   brought into view by the camera: otherwise what is typed next would be lost, or act on the canvas for a
   single key that has a shortcut (F2, or one that the user assigned). A preview needs cells of 6 points, 35%
   zoom with the default font as before: by the size of the card alone, previews would replace the overviews
   that name the state and its duration. Points, because the text of both has a fixed size in points.
15. **`pulldown-cmark` reads Markdown** (MIT, default features off; with it `unicase`, MIT or Apache-2.0;
   `bitflags` and `memchr` were there). A parser of our own for lists, tables, quotes and emphasis would be
   hundreds of lines with cases of its own, and `comrak` renders HTML, which Orbit does not want. The release
   `orbit.exe` grew by 227 KB, documents included (9,474,048 to 9,700,864 bytes). In a release build the crate
   took 4 s to compile and its build script 33 s to compile and run, once, on a busy machine. It gives events,
   not HTML: `src/markdown.rs` turns them into blocks, and HTML stays text.
16. **`ignore` reads ignore files for the file tree** (MIT or Unlicense, default features off; with it
    `globset`, `bstr`, `walkdir`, `same-file`, `winapi-util` and two `crossbeam` crates). `git check-ignore`
    would start a program for each folder and would need a repository that Orbit trusts. Rules of our own would
    differ from Git's in the corners.
    Only its pattern matching is used, not its walk of a tree. The release
    `orbit.exe` went from 9,869,312 to 10,880,512 bytes, the file tree included; the two builds are not of
    the same commit of `main`.
