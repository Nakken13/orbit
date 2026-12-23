# Architecture

| Part | Role |
|---|---|
| `src/pty.rs` | ConPTY, process, job object. Three small threads per terminal: read, write, wait |
| `src/terminal/` | Emulation (`alacritty_terminal`), input encoding, palette, glyph meshes and their cache |
| `src/claude/` | CLI discovery, session hook settings, pipe server, agent state machine |
| `src/bin/orbit-hook.rs` | Hook bridge started by Claude Code |
| `src/model.rs` | Workspaces, sessions, groups, templates, layout undo history |
| `src/persist.rs` | Versioned JSON, atomic replacement |
| `src/git.rs` | Repository metadata read from files; Git runs only for the opt-in dirty check and worktree creation |
| `src/app/` | Window: `mod` (lifecycle), `canvas`, `chrome`, `dialogs`, `keyboard`, `status` |

## Flow

Output: reader thread, emulator, `Waker`. The wake delay depends on visibility: 4 ms active, 33 ms
interactive, 250 ms preview, none in overview, off-screen or minimized. An idle window draws
only the load bar, every 2 s; without that bar it draws nothing.

Input: `raw_input_hook` sends keys either to the UI or to the single active terminal, never both.

Attention: hook, `orbit-hook`, named pipe, `Tracker` (state machine), then the queue, borders, minimap
and optional toasts. This runs on pipe threads, so it works while minimized. Terminal text is never
inspected to guess a state.

Closing: the console is closed, the program gets a grace period, then only its own process is ended.
Quitting waits for terminals that are still closing.

## Trust boundaries

- Terminal output is untrusted: titles are display text, links need Ctrl+click, and clipboard writes
  count only from the active terminal in a focused window. Clipboard reads are refused.
- Repositories are untrusted: Git runs on its own only when every configuration key is on a harmless
  list and Git agrees on which repository it is. Otherwise worktree creation asks for trust.
- Pastes with several lines are shown in full first, unless the program supports bracketed paste.
