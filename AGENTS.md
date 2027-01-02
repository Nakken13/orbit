# AGENTS.md — Orbit

Map, commands and rules for anyone, person or agent, working on this repository.

## Stack

Rust 2024 (1.95+), eframe/egui 0.38 with `glow`, `alacritty_terminal` 0.26, ConPTY, `windows-sys`, `serde_json`. One package, three programs: `orbit`, `orbit-hook`, `orbit-fixture`.

## Repository map

```text
src/app/        window: canvas, bars, dialogs, keyboard, states
src/terminal/   emulation, input encoding, drawing
src/pty.rs      ConPTY and processes
src/claude/     hooks, named pipe, session state machine
src/platform/   Windows: load, processes, notifications, shell
src/git.rs      repository metadata, trust check, worktrees
src/launch.rs   queue of sessions to start, limits, checks before a start
src/letters.rs  letters that a reader cannot see
src/markdown.rs Markdown as blocks of styled words; HTML stays text
src/model.rs    workspaces, groups, templates, layout history
src/objects/    canvas objects beside terminals: saved data
src/persist.rs  versioned JSON, atomic replacement
src/recovery.rs what to reopen: last state, last use, last choice
src/timeline.rs history of events: JSON lines per month, limits, pages
src/prompts.rs  prompts: saved data, variables, Markdown import and export
src/usage/      token counts read from Claude Code transcripts, off by default
src/bin/        orbit-hook (bridge), orbit-fixture (fake sessions)
examples/       gallery (screenshots), bench, probes
tests/          hooks, terminal, interface
docs/orbit-2/   audit, specification and plan of release 2.0
crew/           local tasks, ignored by Git
```

## Verified commands

Run on 2026-12-23:

```bash
cargo fmt --check
python ~/.claude/heavy.py cargo build --release --bins --examples
python ~/.claude/heavy.py cargo test --no-fail-fast
cargo run --release --example gallery -- four 1920 1080 1 out.png
```

One area only: `cargo test --test ui` or `cargo test --lib claude::`. `heavy.py` is the queue of the owner's computer; elsewhere run cargo directly.

## Code rules

- Lines of 110 characters, `cargo fmt`. Few comments, about reasons and limits.
- No blocking call during a frame: files, Git and processes go to worker threads.
- No timer without a visible need. An idle window draws nothing.
- One keyboard owner at a time, decided in `src/app/keyboard.rs`.
- States come from hook events, never from terminal text. Deduced states are marked inferred.
- Changing saved data needs a migration step and a test with old data.
- Text placed in a terminal never ends with Enter unless the user pressed it.
- A new dependency is recorded in `DECISIONS.md` with size and license.
- User-visible text is English, short and exact.

## Secrets and boundaries

See `SECURITY.md`. Prompts, tool input, output and paths never cross the hook pipe; a test enforces it. No real path, name or conversation in fixtures, images or logs.

## Documentation routing

`PRODUCT.md` scope · `CONTRIBUTING.md` process · `SECURITY.md` boundaries · `ARCHITECTURE.md` design · `DECISIONS.md` reasons · `PERFORMANCE.md` figures · `docs/orbit-2/` release 2.0 · `crew/CLAUDE_CONTEXT/AGENTS.md` Crew guide.
